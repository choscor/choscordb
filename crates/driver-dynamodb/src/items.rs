use crate::{connect::MISSING, store::DynamoStore, value::document};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, DriverError, MetadataProperty, Result};
use choscordb_nosql::{
    Dataset, DatasetGroup, DatasetRef, Document, DocumentBatch, DocumentStore, Index,
    KeyedDocument, PageLimit, error::stale,
};
use choscordb_sql_language::{PartiQlStatement, parse_partiql, partiql_whole_table};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

const DEFINED: [&str; 6] = [
    "TableName",
    "AttributeDefinitions",
    "KeySchema",
    "LocalSecondaryIndexes",
    "GlobalSecondaryIndexes",
    "StreamSpecification",
];
const INDEX_DEFINED: [&str; 3] = ["IndexName", "KeySchema", "Projection"];

#[derive(Clone, Debug)]
pub struct Place {
    names: Arc<[String]>,
    key: Json,
}

fn gone(table: &DatasetRef, error: DriverError) -> DriverError {
    match error.vendor_code.as_deref() {
        Some(MISSING) => stale(&table.name),
        _ => error,
    }
}

fn key_names(described: &Json) -> Option<Vec<String>> {
    let mut keys: Vec<_> = described
        .get("KeySchema")?
        .as_array()?
        .iter()
        .map(|key| {
            let name = key.get("AttributeName")?.as_str()?;
            let kind = key.get("KeyType")?.as_str()?;
            Some((kind != "HASH", name.to_owned()))
        })
        .collect::<Option<_>>()?;
    keys.sort();
    Some(keys.into_iter().map(|(_, name)| name).collect())
}

fn index(described: &Json, kind: &str) -> Option<Index> {
    let projection = described.get("Projection")?;
    let mut properties = vec![
        MetadataProperty::available("Type", kind),
        MetadataProperty::available("Keys", key_names(described)?.join(", ")),
    ];
    let texts = [
        ("Projection", projection.get("ProjectionType")),
        ("Status", described.get("IndexStatus")),
    ];
    properties.extend(
        texts.into_iter().filter_map(|(label, value)| {
            Some(MetadataProperty::available(label, value?.as_str()?))
        }),
    );
    Some(Index {
        name: described.get("IndexName")?.as_str()?.to_owned(),
        properties,
    })
}

fn kept(found: &Json, names: &[&str]) -> Map<String, Json> {
    names
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), found.get(*name)?.clone())))
        .collect()
}

fn throughput(found: &Json) -> Option<Json> {
    let given = found.get("ProvisionedThroughput")?;
    let units = kept(given, &["ReadCapacityUnits", "WriteCapacityUnits"]);
    units
        .values()
        .any(|units| units.as_u64() != Some(0))
        .then(|| Json::Object(units))
}

pub(crate) fn defined(described: &Json) -> Json {
    let mut defined = kept(described, &DEFINED);
    for part in ["LocalSecondaryIndexes", "GlobalSecondaryIndexes"] {
        if let Some(Json::Array(indexes)) = defined.get_mut(part) {
            for index in indexes {
                let mut kept = kept(index, &INDEX_DEFINED);
                kept.extend(
                    throughput(index).map(|units| ("ProvisionedThroughput".to_owned(), units)),
                );
                *index = Json::Object(kept);
            }
        }
    }
    match throughput(described) {
        Some(units) => defined.insert("ProvisionedThroughput".into(), units),
        None => defined.insert("BillingMode".into(), "PAY_PER_REQUEST".into()),
    };
    Json::Object(defined)
}

impl DynamoStore {
    pub(crate) async fn describe(&mut self, table: &DatasetRef) -> Result<Json> {
        let mut found = self
            .call("DescribeTable", &json!({ "TableName": table.name }))
            .await
            .map_err(|error| gone(table, error))?;
        found
            .get_mut("Table")
            .map(Json::take)
            .ok_or_else(|| self.unreadable())
    }
}

#[async_trait]
impl DocumentStore for DynamoStore {
    const KEY: &'static str = "";
    const GROUPS: &'static [DatasetGroup] = &[DatasetGroup {
        tag: "table",
        label: "Tables",
        view: false,
    }];
    const NUMBERS: &'static [&'static str] = &["number"];
    type Key = Place;

    async fn collections(
        &mut self,
        _region: &str,
        _group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        let mut datasets = Vec::new();
        let mut body = json!({});
        loop {
            let found = self.call("ListTables", &body).await?;
            let names = found
                .get("TableNames")
                .and_then(Json::as_array)
                .ok_or_else(|| self.unreadable())?;
            datasets.extend(names.iter().filter_map(Json::as_str).map(|name| Dataset {
                name: name.to_owned(),
                properties: Vec::new(),
            }));
            match found.get("LastEvaluatedTableName") {
                Some(Json::String(last)) => body = json!({ "ExclusiveStartTableName": last }),
                _ => return Ok(window.slice(datasets)),
            }
        }
    }

    async fn keys(&mut self, table: &DatasetRef) -> Result<Vec<String>> {
        let described = self.describe(table).await?;
        key_names(&described).ok_or_else(|| self.unreadable())
    }

    async fn indexes(&mut self, table: &DatasetRef) -> Result<Vec<Index>> {
        let described = self.describe(table).await?;
        [
            ("GlobalSecondaryIndexes", "Global"),
            ("LocalSecondaryIndexes", "Local"),
        ]
        .into_iter()
        .filter_map(|(part, kind)| Some((described.get(part)?.as_array()?, kind)))
        .flat_map(|(indexes, kind)| indexes.iter().map(move |found| index(found, kind)))
        .map(|found| found.ok_or_else(|| self.unreadable()))
        .collect()
    }

    async fn definition(&mut self, table: &DatasetRef) -> Result<String> {
        let described = self.describe(table).await?;
        Ok(format!("CREATE TABLE {:#};", defined(&described)))
    }

    async fn documents(
        &mut self,
        table: &DatasetRef,
        after: Option<Place>,
        limit: PageLimit,
    ) -> Result<DocumentBatch<Place>> {
        let (names, mut start) = match after {
            Some(place) => (place.names, Some(place.key)),
            None => (self.keys(table).await?.into(), None),
        };
        loop {
            let mut body = json!({ "TableName": table.name, "Limit": limit.rows });
            if let (Some(start), Some(body)) = (start.take(), body.as_object_mut()) {
                body.insert("ExclusiveStartKey".into(), start);
            }
            let mut found = self
                .call("Scan", &body)
                .await
                .map_err(|error| gone(table, error))?;
            let next = found.get_mut("LastEvaluatedKey").map(Json::take);
            let more = next.is_some();
            let documents = found
                .get("Items")
                .and_then(Json::as_array)
                .ok_or_else(|| self.unreadable())?
                .iter()
                .map(|item| {
                    let key = names
                        .iter()
                        .map(|name| Some((name.clone(), item.get(name)?.clone())))
                        .collect::<Option<Map<_, _>>>();
                    match (key, document(item)) {
                        (Some(key), Some(document)) => Ok(KeyedDocument {
                            key: Place {
                                names: names.clone(),
                                key: Json::Object(key),
                            },
                            document,
                        }),
                        _ => Err(self.unreadable()),
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            if !documents.is_empty() || !more {
                return Ok(DocumentBatch { documents, more });
            }
            start = next;
        }
    }

    async fn query_source(
        &mut self,
        statement: &str,
        limit: PageLimit,
    ) -> Result<Option<(DatasetRef, Vec<Document>)>> {
        let Some(table) = partiql_whole_table(statement) else {
            return Ok(None);
        };
        let text = match parse_partiql(statement) {
            PartiQlStatement::Run { text, .. } => text,
            _ => return Ok(None),
        };
        let found = self.execute(&text, Some(limit.rows as u64), None).await?;
        Ok(Some((
            DatasetRef::new(self.region.clone(), table),
            found.documents,
        )))
    }
}
