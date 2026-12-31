use crate::{
    error::{fields_changed, invalid},
    object::{Dataset, DatasetRef},
    output::Output,
    store::{Browse, BrowsePage, DatasetGroup, Family, Field, Index, PageLimit, Store, Structure},
};
use async_trait::async_trait;
use choscordb_driver_api::{
    CatalogWindow, Column, EditColumn, EditQueryTarget, EditTarget, Result, Row, Value,
    row_estimated_bytes,
};
use std::collections::HashMap;

pub const SAMPLE_DOCUMENTS: usize = 1000;
const SAMPLE_BYTES: usize = 8 * 1024 * 1024;
const OTHER_FIELDS: &str = "(other fields)";
const MIXED: &str = "mixed";
const MISSING: &str = "null";

#[derive(Clone, Debug, PartialEq)]
pub struct FieldValue {
    pub kind: &'static str,
    pub value: Value,
}

pub type Document = Vec<(String, FieldValue)>;

pub struct KeyedDocument<K> {
    pub key: K,
    pub document: Document,
}

pub struct DocumentBatch<K> {
    pub documents: Vec<KeyedDocument<K>>,
    pub more: bool,
}

#[async_trait]
pub trait DocumentStore: Store {
    const KEY: &'static str;
    const GROUPS: &'static [DatasetGroup];
    const NUMBERS: &'static [&'static str];
    type Key: Clone + Send + Sync + 'static;

    async fn collections(
        &mut self,
        database: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)>;
    async fn keys(&mut self, _collection: &DatasetRef) -> Result<Vec<String>> {
        Ok(vec![Self::KEY.into()])
    }
    async fn indexes(&mut self, collection: &DatasetRef) -> Result<Vec<Index>>;
    async fn definition(&mut self, collection: &DatasetRef) -> Result<String>;
    async fn documents(
        &mut self,
        collection: &DatasetRef,
        after: Option<Self::Key>,
        limit: PageLimit,
    ) -> Result<DocumentBatch<Self::Key>>;
    async fn finished(&mut self, _last: Self::Key) -> Result<()> {
        Ok(())
    }
    async fn query_source(
        &mut self,
        statement: &str,
        limit: PageLimit,
    ) -> Result<Option<(DatasetRef, Vec<Document>)>>;
}

const SAMPLE: PageLimit = PageLimit {
    rows: SAMPLE_DOCUMENTS,
    bytes: SAMPLE_BYTES,
};

fn column(name: &str, kind: &str) -> Column {
    Column {
        name: name.into(),
        database_type: kind.into(),
        precision: None,
        scale: None,
        timezone: None,
        nullable: None,
    }
}

fn merged(
    first: &'static str,
    second: &'static str,
    numbers: &'static [&'static str],
) -> &'static str {
    if first == second || second == MISSING {
        return first;
    }
    if first == MISSING {
        return second;
    }
    match (
        numbers.iter().position(|kind| *kind == first),
        numbers.iter().position(|kind| *kind == second),
    ) {
        (Some(left), Some(right)) => numbers.get(left.max(right)).copied().unwrap_or(MIXED),
        _ => MIXED,
    }
}

fn place(keys: &[String], name: &str) -> usize {
    keys.iter()
        .position(|key| key == name)
        .unwrap_or(keys.len())
}

struct Found {
    kind: &'static str,
    documents: usize,
}

fn fields<'a>(
    documents: impl IntoIterator<Item = &'a Document>,
    keys: &[String],
    numbers: &'static [&'static str],
) -> Vec<(String, Found)> {
    let mut order: Vec<(String, Found)> = Vec::new();
    let mut positions: HashMap<&str, usize> = HashMap::new();
    for document in documents {
        for (name, value) in document {
            let next = order.len();
            let position = *positions.entry(name).or_insert(next);
            match order.get_mut(position) {
                Some((_, found)) => {
                    found.kind = merged(found.kind, value.kind, numbers);
                    found.documents += 1;
                }
                None => order.push((
                    name.clone(),
                    Found {
                        kind: value.kind,
                        documents: 1,
                    },
                )),
            }
        }
    }
    order.sort_by_key(|(name, _)| place(keys, name));
    order
}

fn json(value: Value) -> serde_json::Value {
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(value) => value.into(),
        Value::Integer(value) => value.into(),
        Value::Real(value) => value.into(),
        Value::Json(text) => match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => text.into(),
        },
        other => text(other).into(),
    }
}

fn text(value: Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => choscordb_driver_api::real_text(value),
        Value::Decimal(text)
        | Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text)
        | Value::FallbackText { text, .. }
        | Value::Unavailable { reason: text, .. } => text,
        Value::Binary(bytes) => choscordb_driver_api::lowercase_hex(&bytes),
        Value::Deferred { database_type, .. } | Value::DeferredFallback { database_type, .. } => {
            database_type
        }
    }
}

struct Shape {
    kinds: Vec<String>,
    positions: HashMap<String, usize>,
    others: bool,
}

impl Shape {
    fn of(columns: &[Column]) -> Self {
        let others = columns
            .last()
            .is_some_and(|column| column.name == OTHER_FIELDS && column.nullable == Some(false));
        let named = columns.len() - usize::from(others);
        Self {
            kinds: columns
                .iter()
                .take(named)
                .map(|column| column.database_type.clone())
                .collect(),
            positions: columns
                .iter()
                .take(named)
                .enumerate()
                .map(|(index, column)| (column.name.clone(), index))
                .collect(),
            others,
        }
    }

    fn row(&self, document: Document, numbers: &[&str]) -> Result<Row> {
        let mut row = vec![Value::Null; self.kinds.len() + usize::from(self.others)];
        let mut rest = serde_json::Map::new();
        for (name, field) in document {
            let target = self
                .positions
                .get(&name)
                .and_then(|index| Some((row.get_mut(*index)?, self.kinds.get(*index)?)));
            match target {
                Some((cell, kind)) => *cell = fitted(field, kind, numbers),
                None => {
                    rest.insert(name, json(field.value));
                }
            }
        }
        if rest.is_empty() {
            return Ok(row);
        }
        match row.last_mut().filter(|_| self.others) {
            Some(cell) => *cell = Value::Json(serde_json::Value::Object(rest).to_string()),
            None => return Err(fields_changed()),
        }
        Ok(row)
    }
}

fn fitted(field: FieldValue, kind: &str, numbers: &[&str]) -> Value {
    let same = field.kind == kind
        || kind == MIXED
        || kind == MISSING
        || field.value == Value::Null
        || (numbers.contains(&field.kind) && numbers.contains(&kind));
    if same {
        return field.value;
    }
    Value::FallbackText {
        text: text(field.value),
        database_type: field.kind.into(),
    }
}

fn columns(fields: &[(String, Found)], keys: &[String], more: bool) -> Vec<Column> {
    let mut columns: Vec<_> = fields
        .iter()
        .map(|(name, found)| column(name, found.kind))
        .collect();
    if columns.is_empty() {
        columns.extend(keys.iter().map(|key| column(key, MISSING)));
    }
    if more {
        columns.push(Column {
            nullable: Some(false),
            ..column(OTHER_FIELDS, "object")
        });
    }
    columns
}

pub struct DocumentRows {
    waiting: Vec<Document>,
    bytes: usize,
    shape: Option<Shape>,
    keys: Vec<String>,
    numbers: &'static [&'static str],
}

impl DocumentRows {
    pub fn new<S: DocumentStore>() -> Self {
        Self {
            waiting: Vec::new(),
            bytes: 0,
            shape: None,
            keys: vec![S::KEY.into()],
            numbers: S::NUMBERS,
        }
    }

    async fn release(&mut self, output: &mut Output, more: bool) -> Result<()> {
        let shape = match self.shape.take() {
            Some(shape) => shape,
            None => {
                let found = fields(&self.waiting, &self.keys, self.numbers);
                let columns = columns(&found, &self.keys, more);
                let shape = Shape::of(&columns);
                output.begin(columns)?;
                shape
            }
        };
        let rows = std::mem::take(&mut self.waiting)
            .into_iter()
            .map(|document| shape.row(document, self.numbers))
            .collect::<Result<_>>()?;
        self.shape = Some(shape);
        self.bytes = 0;
        output.rows(rows).await
    }

    pub async fn push(
        &mut self,
        documents: Vec<Document>,
        more: bool,
        output: &mut Output,
    ) -> Result<()> {
        self.bytes += documents.iter().map(document_bytes).sum::<usize>();
        self.waiting.extend(documents);
        let ready = self.shape.is_some()
            || !more
            || self.waiting.len() >= SAMPLE.rows
            || self.bytes >= SAMPLE.bytes;
        if ready {
            self.release(output, more).await?;
        }
        Ok(())
    }
}

pub fn document_bytes(document: &Document) -> usize {
    document
        .iter()
        .map(|(name, field)| name.len() + field.value.estimated_bytes())
        .sum()
}

fn edit_column(column: Column, keys: &[String]) -> EditColumn {
    let key = keys.contains(&column.name);
    EditColumn {
        generated: column.database_type == MIXED || column.nullable == Some(false),
        nullable: !key,
        key,
        name: column.name,
        database_type: column.database_type,
    }
}

fn target<S: DocumentStore>(
    dataset: &DatasetRef,
    keys: Vec<String>,
    documents: &[Document],
    more: bool,
) -> EditTarget {
    let found = fields(documents, &keys, S::NUMBERS);
    EditTarget {
        qualified_name: dataset.qualified(),
        parameter_style: String::new(),
        columns: columns(&found, &keys, more)
            .into_iter()
            .map(|column| edit_column(column, &keys))
            .collect(),
        key_columns: keys,
        reason: String::new(),
    }
}

async fn sample<S: DocumentStore>(
    store: &mut S,
    dataset: &DatasetRef,
) -> Result<(Vec<Document>, bool)> {
    let batch = store.documents(dataset, None, SAMPLE).await?;
    let mut last = None;
    let mut documents = Vec::with_capacity(batch.documents.len());
    for KeyedDocument { key, document } in batch.documents {
        documents.push(document);
        last = Some(key);
    }
    if let Some(last) = last {
        store.finished(last).await?;
    }
    Ok((documents, batch.more))
}

pub struct Documents;

#[async_trait]
impl<S: DocumentStore> Family<S> for Documents {
    const GROUPS: &'static [DatasetGroup] = S::GROUPS;
    type Position = Option<S::Key>;

    async fn datasets(
        store: &mut S,
        namespace: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        store.collections(namespace, group, window).await
    }

    async fn structure(store: &mut S, dataset: &DatasetRef) -> Result<Structure> {
        let indexes = store.indexes(dataset).await?;
        let (documents, more) = sample(store, dataset).await?;
        let keys = store.keys(dataset).await?;
        let fields = fields(&documents, &keys, S::NUMBERS)
            .into_iter()
            .map(|(name, found)| {
                let scope = if more { "the first " } else { "" };
                Field {
                    key: keys.contains(&name),
                    column: Column {
                        nullable: Some(!keys.contains(&name)),
                        ..column(&name, found.kind)
                    },
                    properties: vec![choscordb_driver_api::MetadataProperty::available(
                        "Found in",
                        format!(
                            "{} of {scope}{} documents",
                            found.documents,
                            documents.len()
                        ),
                    )],
                }
            })
            .collect();
        Ok(Structure { fields, indexes })
    }

    async fn definition(store: &mut S, dataset: &DatasetRef) -> Result<String> {
        DocumentStore::definition(store, dataset).await
    }

    async fn browse(store: &mut S, dataset: &DatasetRef) -> Result<Browse<Self::Position>> {
        let (documents, more) = sample(store, dataset).await?;
        let keys = store.keys(dataset).await?;
        let found = fields(&documents, &keys, S::NUMBERS);
        Ok(Browse {
            columns: columns(&found, &keys, more),
            start: None,
        })
    }

    async fn page(
        store: &mut S,
        dataset: &DatasetRef,
        columns: &[Column],
        position: Self::Position,
        limit: PageLimit,
    ) -> Result<BrowsePage<Self::Position>> {
        let ended = position.clone();
        let batch = store.documents(dataset, position, limit).await?;
        let shape = Shape::of(columns);
        let mut page = BrowsePage {
            rows: Vec::new(),
            next: None,
        };
        let mut used = 0;
        let mut last = None;
        for KeyedDocument { key, document } in batch.documents {
            let mut row = shape.row(document, S::NUMBERS)?;
            row.shrink_to_fit();
            used += std::mem::size_of::<Row>() + row_estimated_bytes(&row);
            if used > limit.bytes && !page.rows.is_empty() {
                page.next = Some(last);
                return Ok(page);
            }
            page.rows.push(row);
            last = Some(key);
        }
        if batch.more {
            page.next = Some(last);
        } else if let Some(last) = last.or(ended) {
            store.finished(last).await?;
        }
        Ok(page)
    }

    async fn edit_target(store: &mut S, dataset: &DatasetRef) -> Result<EditTarget> {
        let (documents, more) = sample(store, dataset).await?;
        let keys = store.keys(dataset).await?;
        Ok(target::<S>(dataset, keys, &documents, more))
    }

    async fn edit_query(
        store: &mut S,
        statement: &str,
        names: Vec<String>,
    ) -> Result<EditQueryTarget> {
        let Some((dataset, documents)) = store.query_source(statement, SAMPLE).await? else {
            return Ok(EditQueryTarget::read_only(
                "Only complete documents of one collection can be edited.",
            ));
        };
        let keys = store.keys(&dataset).await?;
        if names.is_empty() {
            return Err(invalid("The result has no fields."));
        }
        let target = target::<S>(&dataset, keys, &documents, false);
        let sources = names
            .into_iter()
            .map(|name| {
                let known = target.columns.iter().any(|column| column.name == name);
                if known { name } else { String::new() }
            })
            .collect::<Vec<_>>();
        let width = sources.len();
        Ok(EditQueryTarget::resolve(target, sources, width))
    }
}

#[cfg(test)]
mod tests;
