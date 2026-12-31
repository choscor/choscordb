use crate::{DatasetRef, error::invalid, store::Store};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use choscordb_driver_api::{
    BackupObject, BackupRows, BackupScript, DriverError, ErrorKind, RecordChunk, Result,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PartName {
    pub kind: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct StoredPart {
    pub label: String,
    pub part: PartName,
    pub definition: String,
    pub source: Option<DatasetRef>,
    pub finish: Option<(String, String)>,
    pub after_records: bool,
    pub adds_to_existing: bool,
}

impl StoredPart {
    pub fn new(kind: &str, name: &str, definition: String) -> Self {
        Self {
            label: name.to_owned(),
            part: PartName {
                kind: kind.to_owned(),
                name: name.to_owned(),
            },
            definition,
            source: None,
            finish: None,
            after_records: false,
            adds_to_existing: false,
        }
    }

    pub fn with_records(self, source: DatasetRef) -> Self {
        Self {
            source: Some(source),
            ..self
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stored {
    pub scope: String,
    pub parts: Vec<StoredPart>,
    pub left_out: Vec<String>,
}

const LONGEST_WAIT: Duration = Duration::from_secs(600);
const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(3);

pub struct Patience {
    pause: Duration,
    ends: Instant,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            pause: FIRST_PAUSE,
            ends: Instant::now() + LONGEST_WAIT,
        }
    }
}

impl Patience {
    pub async fn wait(&mut self, too_long: &str) -> Result<()> {
        if Instant::now() >= self.ends {
            return Err(DriverError::new(ErrorKind::ResourceLimit, too_long));
        }
        tokio::time::sleep_until(self.ends.min(Instant::now() + self.pause)).await;
        self.pause = (self.pause * 2).min(LONGEST_PAUSE);
        Ok(())
    }
}

pub struct Records {
    pub part: PartName,
    pub content: String,
    pub count: u64,
    pub next: Option<String>,
}

#[async_trait]
pub trait Transfer: Store {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored>;
    async fn taken(&mut self, part: &PartName) -> Result<bool>;
    async fn create(&mut self, part: &PartName, definition: &str) -> Result<()>;
    async fn settle(&mut self, _part: &PartName) -> Result<()> {
        Ok(())
    }
    async fn records(&mut self, source: &DatasetRef, after: Option<String>) -> Result<Records>;
    async fn add(&mut self, part: &PartName, content: &str) -> Result<()>;
    async fn count(&mut self, part: &PartName) -> Result<Option<u64>>;
    async fn finish(&mut self, _part: &PartName, _definition: &str) -> Result<()> {
        Ok(())
    }
    async fn remove(&mut self, part: &PartName) -> Result<()>;
    async fn keep(&mut self) -> Result<()> {
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    Taken(PartName),
    Create(PartName, String),
    Settle(PartName),
    Add(PartName, String),
    Count(PartName),
    Finish(PartName, String),
    Remove(PartName),
}

fn internal(error: serde_json::Error) -> DriverError {
    DriverError::new(ErrorKind::Internal, error.to_string())
}

fn written(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(internal)
}

pub fn damaged() -> DriverError {
    invalid("The backup has a part that ChoscorDB cannot read.")
}

pub fn packed(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn unpacked(text: &str) -> Result<Vec<u8>> {
    STANDARD.decode(text).map_err(|_| damaged())
}

fn objects(stored: StoredPart) -> Result<Vec<BackupObject>> {
    let part = stored.part;
    let finish = stored
        .finish
        .map(|(label, definition)| {
            Ok(BackupObject {
                label,
                create: vec![written(&Step::Finish(part.clone(), definition))?],
                after_rows: true,
                belongs_to_table: true,
                ..Default::default()
            })
        })
        .transpose()?;
    let rows = stored
        .source
        .map(|source| {
            Ok(BackupRows {
                source: written(&(source.namespace, source.name))?,
                columns: Vec::new(),
                insert: String::new(),
                batch: Default::default(),
                count: Some(written(&Step::Count(part.clone()))?),
            })
        })
        .transpose()?;
    let taken = if stored.adds_to_existing {
        None
    } else {
        Some(written(&Step::Taken(part.clone()))?)
    };
    let object = BackupObject {
        label: stored.label,
        taken,
        create: vec![
            written(&Step::Create(part.clone(), stored.definition))?,
            written(&Step::Settle(part.clone()))?,
        ],
        drop: Some(written(&Step::Remove(part))?),
        belongs_to_table: rows.is_some(),
        rows,
        after_rows: stored.after_records,
    };
    Ok(std::iter::once(object).chain(finish).collect())
}

pub(crate) fn script(stored: Stored) -> Result<BackupScript> {
    let mut script = BackupScript {
        scope: stored.scope,
        left_out: stored.left_out,
        ..Default::default()
    };
    for part in stored.parts {
        script.objects.extend(objects(part)?);
    }
    Ok(script)
}

pub(crate) async fn read<S: Transfer>(
    store: &mut S,
    source: &str,
    after: Option<String>,
) -> Result<RecordChunk> {
    let (namespace, name): (String, String) =
        serde_json::from_str(source).map_err(|_| damaged())?;
    let source = DatasetRef { namespace, name };
    let records = store.records(&source, after).await?;
    Ok(RecordChunk {
        step: written(&Step::Add(records.part, records.content))?,
        records: records.count,
        next: records.next,
    })
}

fn uncertain(error: DriverError) -> DriverError {
    match error.kind {
        ErrorKind::Timeout => DriverError {
            kind: ErrorKind::OutcomeUnknown,
            ..error
        },
        _ => error,
    }
}

pub(crate) async fn perform<S: Transfer>(store: &mut S, step: &str) -> Result<Option<String>> {
    let step: Step = serde_json::from_str(step).map_err(|_| damaged())?;
    match step {
        Step::Taken(part) => Ok(store.taken(&part).await?.then(String::new)),
        Step::Count(part) => Ok(store.count(&part).await?.map(|count| count.to_string())),
        Step::Create(part, definition) => {
            let created = store.create(&part, &definition).await;
            created.map(|()| None).map_err(uncertain)
        }
        Step::Settle(part) => store.settle(&part).await.map(|()| None),
        Step::Add(part, content) => store.add(&part, &content).await.map(|()| None),
        Step::Finish(part, definition) => store.finish(&part, &definition).await.map(|()| None),
        Step::Remove(part) => store.remove(&part).await.map(|()| None),
    }
}

#[cfg(test)]
mod tests;
