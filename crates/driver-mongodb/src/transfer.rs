use crate::{
    command::{Cursor, count},
    documents::{VIEW, name, text},
    error::{NAME, flag},
    store::MongoStore,
};
use async_trait::async_trait;
use bson::{Bson, Document, doc};
use choscordb_driver_api::Result;
use choscordb_nosql::{
    DatasetRef, PartName, Records, Stored, StoredPart, Transfer, damaged, error::unreadable,
    packed, unpacked,
};

const COLLECTION: &str = "collection";
const BATCH: i32 = 1000;
const RULES: [&str; 3] = ["validator", "validationLevel", "validationAction"];
const ID_INDEX: &str = "_id_";

fn encoded(document: &Document) -> Result<String> {
    let bytes = document.to_vec().map_err(|_| unreadable(NAME))?;
    Ok(packed(&bytes))
}

fn decoded(text: &str) -> Result<Document> {
    Document::from_reader(unpacked(text)?.as_slice()).map_err(|_| damaged())
}

fn all_documents(text: &str) -> Result<Vec<Bson>> {
    let bytes = unpacked(text)?;
    let mut rest = bytes.as_slice();
    let mut documents = Vec::new();
    while !rest.is_empty() {
        let document = Document::from_reader(&mut rest).map_err(|_| damaged())?;
        documents.push(Bson::Document(document));
    }
    Ok(documents)
}

fn finish(rules: Document, indexes: Vec<Document>) -> Result<Option<String>> {
    if rules.is_empty() && indexes.is_empty() {
        return Ok(None);
    }
    let indexes: Vec<_> = indexes.into_iter().map(Bson::Document).collect();
    encoded(&doc! { "rules": rules, "indexes": indexes }).map(Some)
}

impl MongoStore {
    async fn collections_to_store(
        &mut self,
        chosen: Option<&[DatasetRef]>,
    ) -> Result<Vec<(DatasetRef, Document)>> {
        let mut found = Vec::new();
        if let Some(chosen) = chosen {
            for collection in chosen {
                found.push((collection.clone(), self.info(collection).await?));
            }
            return Ok(found);
        }
        let database = self.database.clone();
        let command = doc! {
            "listCollections": 1, "filter": { "name": { "$not": { "$regex": "^system\\." } } },
        };
        for info in self.all(&database, command).await? {
            found.push((DatasetRef::new(&database, name(&info)?), info));
        }
        found.sort_by(|(left, _), (right, _)| left.name.cmp(&right.name));
        Ok(found)
    }

    async fn part(&mut self, collection: DatasetRef, info: &Document) -> Result<StoredPart> {
        let mut options = info.get_document("options").cloned().unwrap_or_default();
        let mut rules = Document::new();
        for rule in RULES {
            if let Some(value) = options.remove(rule) {
                rules.insert(rule, value);
            }
        }
        let is_view = text(info, "type") == Some(VIEW);
        let mut part = StoredPart::new(COLLECTION, &collection.name, encoded(&options)?);
        if is_view {
            part.after_records = true;
            return Ok(part);
        }
        let mut indexes = self.index_list(&collection).await?;
        indexes.retain(|index| text(index, "name") != Some(ID_INDEX) && !flag(index, "clustered"));
        for index in &mut indexes {
            index.remove("ns");
            if !index.contains_key("collation") {
                index.insert("collation", doc! { "locale": "simple" });
            }
        }
        part.finish = finish(rules, indexes)?.map(|definition| {
            let label = format!("the indexes and rules of {}", collection.name);
            (label, definition)
        });
        Ok(part.with_records(collection))
    }

    async fn read_batch(
        &mut self,
        collection: &DatasetRef,
        after: Option<String>,
    ) -> Result<crate::command::Batch> {
        if after.is_some() {
            let cursor = self.reading.take().ok_or_else(|| unreadable(NAME))?;
            return self.next_batch(cursor).await;
        }
        self.reading = None;
        let find = doc! { "find": &collection.name, "filter": {}, "batchSize": BATCH };
        self.batch(&collection.namespace, find).await
    }
}

pub(crate) type Reading = Option<Cursor>;

#[async_trait]
impl Transfer for MongoStore {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored> {
        let mut stored = Stored {
            scope: self.database.clone(),
            ..Default::default()
        };
        for (collection, info) in self.collections_to_store(chosen).await? {
            let encrypted = info
                .get_document("options")
                .is_ok_and(|options| options.contains_key("encryptedFields"));
            if encrypted {
                stored
                    .left_out
                    .push(format!("{} (it has encrypted fields)", collection.name));
            } else {
                stored.parts.push(self.part(collection, &info).await?);
            }
        }
        Ok(stored)
    }

    async fn taken(&mut self, part: &PartName) -> Result<bool> {
        let database = self.database.clone();
        let command = doc! {
            "listCollections": 1, "nameOnly": true, "filter": { "name": &part.name },
        };
        Ok(!self.all(&database, command).await?.is_empty())
    }

    async fn create(&mut self, part: &PartName, definition: &str) -> Result<()> {
        let mut command = doc! { "create": &part.name };
        command.extend(decoded(definition)?);
        let database = self.database.clone();
        self.command(&database, command).await.map(drop)
    }

    async fn records(&mut self, source: &DatasetRef, after: Option<String>) -> Result<Records> {
        let batch = self.read_batch(source, after).await?;
        let mut bytes = Vec::new();
        for document in &batch.documents {
            document
                .to_writer(&mut bytes)
                .map_err(|_| unreadable(NAME))?;
        }
        self.reading = batch.next;
        Ok(Records {
            part: PartName {
                kind: COLLECTION.into(),
                name: source.name.clone(),
            },
            content: packed(&bytes),
            count: batch.documents.len() as u64,
            next: self.reading.is_some().then(String::new),
        })
    }

    async fn add(&mut self, part: &PartName, content: &str) -> Result<()> {
        let documents = all_documents(content)?;
        if documents.is_empty() {
            return Ok(());
        }
        let sent = documents.len() as u64;
        let database = self.database.clone();
        let command = doc! { "insert": &part.name, "documents": documents, "ordered": true };
        let reply = self.command(&database, command).await?;
        if count(&reply, "n") == sent {
            Ok(())
        } else {
            Err(unreadable(NAME))
        }
    }

    async fn count(&mut self, part: &PartName) -> Result<Option<u64>> {
        let database = self.database.clone();
        let command = doc! {
            "aggregate": &part.name, "pipeline": [{ "$count": "n" }], "cursor": {},
        };
        let found = self.all(&database, command).await?;
        Ok(Some(found.first().map_or(0, |found| count(found, "n"))))
    }

    async fn finish(&mut self, part: &PartName, definition: &str) -> Result<()> {
        let mut definition = decoded(definition)?;
        let database = self.database.clone();
        if let Some(Bson::Array(indexes)) = definition.remove("indexes")
            && !indexes.is_empty()
        {
            let command = doc! { "createIndexes": &part.name, "indexes": indexes };
            self.command(&database, command).await?;
        }
        if let Some(Bson::Document(rules)) = definition.remove("rules")
            && !rules.is_empty()
        {
            let mut command = doc! { "collMod": &part.name };
            command.extend(rules);
            self.command(&database, command).await?;
        }
        Ok(())
    }

    async fn remove(&mut self, part: &PartName) -> Result<()> {
        let database = self.database.clone();
        if !self.taken(part).await? {
            return Ok(());
        }
        self.command(&database, doc! { "drop": &part.name })
            .await
            .map(drop)
    }
}
