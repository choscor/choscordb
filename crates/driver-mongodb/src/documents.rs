use crate::{
    error::{NAME, NAMESPACE_NOT_FOUND, NOT_ON_VIEW, flag, has_code, whole},
    statement::{Answer, compile},
    store::{MongoStore, parse},
    value::{fields, json_text, shell_text},
};
use async_trait::async_trait;
use bson::{Bson, Document, doc};
use choscordb_driver_api::{CatalogWindow, MetadataProperty, Result};
use choscordb_nosql::{
    Dataset, DatasetGroup, DatasetRef, DocumentBatch, DocumentStore, Index, KeyedDocument,
    PageLimit, document_bytes,
    error::{stale, unreadable},
};
use choscordb_sql_language::{
    MongoStatement, SqlDialect, format_sql, mongo_collection, mongo_text,
};

pub(crate) const VIEW: &str = "view";

#[derive(Clone, Debug)]
pub enum MongoKey {
    Id(Bson),
    Skip(u64),
}

pub(crate) fn text<'a>(info: &'a Document, field: &str) -> Option<&'a str> {
    info.get_str(field).ok()
}

pub(crate) fn name(info: &Document) -> Result<String> {
    info.get_str("name")
        .map(str::to_owned)
        .map_err(|_| unreadable(NAME))
}

fn property(info: &Document, label: &str, field: &str) -> Option<MetadataProperty> {
    let value = info.get(field)?;
    Some(match value {
        Bson::String(text) => MetadataProperty::available(label, text),
        Bson::Boolean(flag) => MetadataProperty::flag(label, *flag),
        other => MetadataProperty::available(label, json_text(other)),
    })
}

fn dataset(info: &Document) -> Result<Dataset> {
    let kind = match info.get_str("type") {
        Ok("timeseries") => "Time series",
        Ok(VIEW) => "View",
        _ => "Collection",
    };
    let mut properties = vec![MetadataProperty::available("Type", kind)];
    if let Ok(options) = info.get_document("options") {
        properties.extend(
            [
                ("Source", "viewOn"),
                ("Pipeline", "pipeline"),
                ("Capped", "capped"),
                ("Maximum size", "size"),
                ("Validator", "validator"),
            ]
            .into_iter()
            .filter_map(|(label, field)| property(options, label, field)),
        );
    }
    Ok(Dataset {
        name: name(info)?,
        properties,
    })
}

fn index(info: &Document) -> Result<Index> {
    let keys = info.get_document("key").map_err(|_| unreadable(NAME))?;
    let primary = keys.len() == 1 && keys.contains_key("_id");
    let mut properties = vec![
        MetadataProperty::available("Definition", json_text(&Bson::Document(keys.clone()))),
        MetadataProperty::flag("Unique", primary || flag(info, "unique")),
    ];
    properties.extend(
        [
            ("Sparse", "sparse"),
            ("Expires after (seconds)", "expireAfterSeconds"),
            ("Partial filter", "partialFilterExpression"),
            ("Hidden", "hidden"),
        ]
        .into_iter()
        .filter_map(|(label, field)| property(info, label, field)),
    );
    Ok(Index {
        name: name(info)?,
        properties,
    })
}

fn formatted(statement: &str) -> Result<String> {
    use choscordb_sql_language::{FormatOptions, FormatStyle};
    let options = FormatOptions {
        indent: 2,
        uppercase_keywords: false,
    };
    format_sql(
        statement,
        SqlDialect::MongoShell,
        options,
        FormatStyle::Pretty,
    )
    .map_err(|_| unreadable(NAME))
}

impl MongoStore {
    pub(crate) async fn info(&mut self, collection: &DatasetRef) -> Result<Document> {
        let command = doc! { "listCollections": 1, "filter": { "name": &collection.name } };
        self.all(&collection.namespace, command)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| stale("The collection"))
    }

    pub(crate) async fn index_list(&mut self, collection: &DatasetRef) -> Result<Vec<Document>> {
        let command = doc! { "listIndexes": &collection.name };
        match self.all(&collection.namespace, command).await {
            Err(error) if has_code(&error, NOT_ON_VIEW) => Ok(Vec::new()),
            Err(error) if has_code(&error, NAMESPACE_NOT_FOUND) => Err(stale("The collection")),
            result => result,
        }
    }

    async fn first_key(&mut self, collection: &DatasetRef) -> Result<Option<MongoKey>> {
        let info = self.info(collection).await?;
        let keyed = text(&info, "type") == Some("collection")
            && (info.contains_key("idIndex")
                || info
                    .get_document("options")
                    .is_ok_and(|options| options.contains_key("clusteredIndex")));
        Ok((!keyed).then_some(MongoKey::Skip(0)))
    }

    async fn read(
        &mut self,
        database: &str,
        command: Document,
        limit: PageLimit,
        last: Option<&Bson>,
    ) -> Result<(Vec<(Bson, choscordb_nosql::Document)>, bool)> {
        let mut batch = self.batch(database, command).await?;
        let mut documents = Vec::new();
        let mut bytes = 0;
        loop {
            for document in batch.documents {
                let key = document.get("_id").cloned().unwrap_or(Bson::Null);
                if documents.is_empty()
                    && last.is_some_and(|last| json_text(last) == json_text(&key))
                {
                    continue;
                }
                if documents.len() == limit.rows || bytes > limit.bytes {
                    self.close_cursor(batch.next).await?;
                    return Ok((documents, true));
                }
                let document = fields(document);
                bytes += document_bytes(&document);
                documents.push((key, document));
            }
            match batch.next {
                Some(cursor) => batch = self.next_batch(cursor).await?,
                None => return Ok((documents, false)),
            }
        }
    }
}

#[async_trait]
impl DocumentStore for MongoStore {
    const KEY: &'static str = "_id";
    const GROUPS: &'static [DatasetGroup] = &[
        DatasetGroup {
            tag: "table",
            label: "Collections",
            view: false,
        },
        DatasetGroup {
            tag: "view",
            label: "Views",
            view: true,
        },
    ];
    const NUMBERS: &'static [&'static str] = &["int", "long", "double"];
    type Key = MongoKey;

    async fn collections(
        &mut self,
        database: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        let kind = if group.view {
            Bson::String(VIEW.into())
        } else {
            Bson::Document(doc! { "$ne": VIEW })
        };
        let command = doc! {
            "listCollections": 1, "authorizedCollections": true,
            "filter": { "type": kind, "name": { "$not": { "$regex": "^system\\." } } },
        };
        let mut datasets = self
            .all(database, command)
            .await?
            .iter()
            .map(dataset)
            .collect::<Result<Vec<_>>>()?;
        datasets.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(window.slice(datasets))
    }

    async fn indexes(&mut self, collection: &DatasetRef) -> Result<Vec<Index>> {
        self.index_list(collection)
            .await?
            .iter()
            .map(index)
            .collect()
    }

    async fn definition(&mut self, collection: &DatasetRef) -> Result<String> {
        let info = self.info(collection).await?;
        let mut options = info.get_document("options").cloned().unwrap_or_default();
        let database = format!("db.getSiblingDB({})", mongo_text(&collection.namespace));
        let name = mongo_text(&collection.name);
        let shown = |options: &Document| shell_text(&Bson::Document(options.clone()));
        if text(&info, "type") == Some(VIEW) {
            let source = options.remove("viewOn").unwrap_or(Bson::Null);
            let pipeline = options
                .remove("pipeline")
                .unwrap_or(Bson::Array(Vec::new()));
            return formatted(&format!(
                "{database}.createView({name}, {}, {}, {});",
                shell_text(&source),
                shell_text(&pipeline),
                shown(&options)
            ));
        }
        let mut statement = if options.is_empty() {
            format!("{database}.createCollection({name});")
        } else {
            format!("{database}.createCollection({name}, {});", shown(&options))
        };
        let target = mongo_collection(&[collection.namespace.clone(), collection.name.clone()]);
        for mut index in self.index_list(collection).await? {
            index.remove("v");
            index.remove("ns");
            let keys = index.remove("key").unwrap_or(Bson::Null);
            if text(&index, "name") != Some("_id_") {
                statement.push_str(&format!(
                    "\n{target}.createIndex({}, {});",
                    shell_text(&keys),
                    shown(&index)
                ));
            }
        }
        formatted(&statement)
    }

    async fn documents(
        &mut self,
        collection: &DatasetRef,
        after: Option<MongoKey>,
        limit: PageLimit,
    ) -> Result<DocumentBatch<MongoKey>> {
        let start = match after {
            None => self.first_key(collection).await?,
            after => after,
        };
        let rows = i64::try_from(limit.rows).unwrap_or(i64::MAX - 2);
        let mut command = doc! { "find": &collection.name, "filter": {} };
        let (last, skipped) = match start {
            Some(MongoKey::Skip(skipped)) => {
                command.insert("skip", i64::try_from(skipped).unwrap_or(i64::MAX));
                (None, Some(skipped))
            }
            Some(MongoKey::Id(id)) => {
                command.insert("min", doc! { "_id": id.clone() });
                command.insert("hint", doc! { "_id": 1 });
                command.insert("sort", doc! { "_id": 1 });
                (Some(id), None)
            }
            None => {
                command.insert("hint", doc! { "_id": 1 });
                command.insert("sort", doc! { "_id": 1 });
                (None, None)
            }
        };
        let fetched = rows + 1 + i64::from(last.is_some());
        command.insert("limit", fetched);
        command.insert("batchSize", fetched);
        let (documents, more) = self
            .read(&collection.namespace, command, limit, last.as_ref())
            .await?;
        let documents = documents
            .into_iter()
            .zip(1u64..)
            .map(|((id, document), count)| KeyedDocument {
                key: match skipped {
                    Some(skipped) => MongoKey::Skip(skipped + count),
                    None => MongoKey::Id(id),
                },
                document,
            })
            .collect();
        Ok(DocumentBatch { documents, more })
    }

    async fn query_source(
        &mut self,
        statement: &str,
        limit: PageLimit,
    ) -> Result<Option<(DatasetRef, Vec<choscordb_nosql::Document>)>> {
        let MongoStatement::Command(command) = parse(statement)? else {
            return Ok(None);
        };
        let step = compile(&command, &self.database)?;
        let Some(name) = &command.collection else {
            return Ok(None);
        };
        let plain = step.answer == Answer::Batches
            && step.command.contains_key("find")
            && !step.command.contains_key("projection")
            && !step.command.contains_key("returnKey");
        let database = step.database.unwrap_or_else(|| self.database.clone());
        let collection = DatasetRef::new(&database, name);
        if !plain || text(&self.info(&collection).await?, "type") != Some("collection") {
            return Ok(None);
        }
        let mut find = step.command;
        let rows = i64::try_from(limit.rows).unwrap_or(i64::MAX);
        let asked = whole(find.get("limit")).filter(|asked| *asked > 0);
        find.insert("limit", asked.map_or(rows, |asked| asked.min(rows)));
        let (documents, _) = self.read(&database, find, limit, None).await?;
        let documents = documents
            .into_iter()
            .map(|(_, document)| document)
            .collect();
        Ok(Some((collection, documents)))
    }
}
