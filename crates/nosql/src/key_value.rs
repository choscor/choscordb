use crate::{
    object::{Dataset, DatasetRef},
    store::{Browse, BrowsePage, DatasetGroup, Family, Field, PageLimit, Store, Structure},
};
use async_trait::async_trait;
use choscordb_driver_api::{
    CatalogWindow, Column, EditColumn, EditQueryTarget, EditTarget, Result, Row, Value,
    row_estimated_bytes,
};
use std::{
    collections::{HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex, PoisonError},
};

pub const KEY: &str = "key";
pub const TYPE: &str = "type";
pub const TTL: &str = "ttl";
pub const VALUE: &str = "value";
const KINDS: [(&str, &str); 4] = [
    (KEY, "string"),
    (TYPE, "string"),
    (TTL, "seconds"),
    (VALUE, "string"),
];
const MAX_REMEMBERED: usize = 1_000_000;

pub struct Entry {
    pub kind: String,
    pub seconds: Option<i64>,
    pub value: Value,
}

pub struct KeyBatch<C> {
    pub keys: Vec<Vec<u8>>,
    pub next: Option<C>,
}

#[async_trait]
pub trait KeyValueStore: Store {
    const GROUPS: &'static [DatasetGroup];
    type Cursor: Clone + Send + Sync + 'static;

    async fn key_groups(
        &mut self,
        database: &str,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)>;
    async fn definition(&mut self, group: &DatasetRef) -> Result<String>;
    async fn keys(
        &mut self,
        group: &DatasetRef,
        after: Option<Self::Cursor>,
        count: usize,
    ) -> Result<KeyBatch<Self::Cursor>>;
    async fn entries(&mut self, group: &DatasetRef, keys: &[Vec<u8>])
    -> Result<Vec<Option<Entry>>>;
}

fn columns() -> Vec<Column> {
    KINDS
        .into_iter()
        .map(|(name, kind)| Column {
            name: name.into(),
            database_type: kind.into(),
            precision: None,
            scale: None,
            timezone: None,
            nullable: Some(name == TTL),
        })
        .collect()
}

pub fn text_or_binary(bytes: Vec<u8>) -> Value {
    match String::from_utf8(bytes) {
        Ok(text) => Value::Text(text),
        Err(error) => Value::Binary(error.into_bytes()),
    }
}

fn row(key: Vec<u8>, entry: Entry) -> Row {
    vec![
        text_or_binary(key),
        Value::Text(entry.kind),
        entry.seconds.map_or(Value::Null, Value::Integer),
        entry.value,
    ]
}

type Seen = Arc<Mutex<HashSet<u64>>>;

fn mark(key: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone)]
pub struct KeyPosition<C> {
    cursor: Option<C>,
    ended: bool,
    waiting: VecDeque<Vec<u8>>,
    seen: Seen,
}

impl<C> KeyPosition<C> {
    fn start() -> Self {
        Self {
            cursor: None,
            ended: false,
            waiting: VecDeque::new(),
            seen: Seen::default(),
        }
    }

    fn remember(&self, shown: Vec<u64>) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.len() + shown.len() <= MAX_REMEMBERED {
            seen.extend(shown);
        }
    }

    fn accept(&mut self, batch: KeyBatch<C>, shown: &mut HashSet<u64>) {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        self.ended = batch.next.is_none();
        self.cursor = batch.next;
        self.waiting.extend(
            batch
                .keys
                .into_iter()
                .filter(|key| !seen.contains(&mark(key)) && shown.insert(mark(key))),
        );
    }
}

pub struct KeyValues;

#[async_trait]
impl<S: KeyValueStore> Family<S> for KeyValues {
    const GROUPS: &'static [DatasetGroup] = S::GROUPS;
    type Position = KeyPosition<S::Cursor>;

    async fn datasets(
        store: &mut S,
        namespace: &str,
        _group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        store.key_groups(namespace, window).await
    }

    async fn structure(_store: &mut S, _dataset: &DatasetRef) -> Result<Structure> {
        Ok(Structure {
            fields: columns()
                .into_iter()
                .map(|column| Field {
                    key: column.name == KEY,
                    column,
                    properties: Vec::new(),
                })
                .collect(),
            indexes: Vec::new(),
        })
    }

    async fn definition(store: &mut S, dataset: &DatasetRef) -> Result<String> {
        store.definition(dataset).await
    }

    async fn browse(_store: &mut S, _dataset: &DatasetRef) -> Result<Browse<Self::Position>> {
        Ok(Browse {
            columns: columns(),
            start: KeyPosition::start(),
        })
    }

    async fn page(
        store: &mut S,
        dataset: &DatasetRef,
        _columns: &[Column],
        mut position: Self::Position,
        limit: PageLimit,
    ) -> Result<BrowsePage<Self::Position>> {
        let mut rows: Vec<Row> = Vec::new();
        let mut found: HashSet<u64> = position.waiting.iter().map(|key| mark(key)).collect();
        let mut shown = Vec::new();
        let mut used = 0;
        while rows.len() < limit.rows && used < limit.bytes {
            if position.waiting.is_empty() {
                if position.ended {
                    break;
                }
                let batch = store
                    .keys(dataset, position.cursor.take(), limit.rows)
                    .await?;
                position.accept(batch, &mut found);
                continue;
            }
            let count = (limit.rows - rows.len()).min(position.waiting.len());
            let mut keys: VecDeque<_> = position.waiting.drain(..count).collect();
            let mut entries = store
                .entries(dataset, keys.make_contiguous())
                .await?
                .into_iter();
            while let Some(key) = keys.pop_front() {
                let Some(entry) = entries.next().flatten() else {
                    continue;
                };
                let mut row = row(key.clone(), entry);
                row.shrink_to_fit();
                used += std::mem::size_of::<Row>() + row_estimated_bytes(&row);
                if used > limit.bytes && !rows.is_empty() {
                    keys.push_front(key);
                    break;
                }
                shown.push(mark(&key));
                rows.push(row);
            }
            keys.append(&mut position.waiting);
            position.waiting = keys;
        }
        position.remember(shown);
        let more = !position.ended || !position.waiting.is_empty();
        Ok(BrowsePage {
            rows,
            next: more.then_some(position),
        })
    }

    async fn edit_target(_store: &mut S, dataset: &DatasetRef) -> Result<EditTarget> {
        Ok(EditTarget {
            qualified_name: dataset.qualified(),
            parameter_style: String::new(),
            columns: columns()
                .into_iter()
                .map(|column| EditColumn {
                    generated: column.name == TYPE,
                    nullable: column.name == TTL,
                    key: column.name == KEY,
                    name: column.name,
                    database_type: column.database_type,
                })
                .collect(),
            key_columns: vec![KEY.into()],
            reason: String::new(),
        })
    }

    async fn edit_query(
        _store: &mut S,
        _statement: &str,
        _columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        Ok(EditQueryTarget::read_only(
            "The result of a command is read-only. Open a key group to edit its keys.",
        ))
    }
}
