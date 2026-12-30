use crate::{
    error::{NAME, UNAUTHORIZED, has_code, whole},
    statement::{Answer, Step},
    store::MongoStore,
    value::{field_value, fields},
    wire,
};
use bson::{Bson, Document, doc};
use choscordb_driver_api::{Column, DriverError, ErrorKind, Result, Row};
use choscordb_nosql::{DocumentRows, FieldValue, Output, error::unreadable};

const FIRST_BATCH: i32 = 100;
const VALUE: &str = "value";

pub(crate) struct Batch {
    pub(crate) documents: Vec<Document>,
    pub(crate) next: Option<Cursor>,
}

pub(crate) struct Cursor {
    id: i64,
    database: String,
    collection: String,
}

fn batch(mut reply: Document) -> Result<Batch> {
    let broken = || unreadable(NAME);
    let Some(Bson::Document(mut cursor)) = reply.remove("cursor") else {
        return Err(broken());
    };
    let id = whole(cursor.get("id")).ok_or_else(broken)?;
    let namespace = cursor.get_str("ns").map_err(|_| broken())?.to_owned();
    let (database, collection) = namespace.split_once('.').ok_or_else(broken)?;
    let Some(Bson::Array(values)) = cursor
        .remove("firstBatch")
        .or_else(|| cursor.remove("nextBatch"))
    else {
        return Err(broken());
    };
    Ok(Batch {
        documents: values
            .into_iter()
            .map(|value| match value {
                Bson::Document(document) => Ok(document),
                _ => Err(broken()),
            })
            .collect::<Result<_>>()?,
        next: (id != 0).then(|| Cursor {
            id,
            database: database.into(),
            collection: collection.into(),
        }),
    })
}

fn value_column(name: &str, field: Option<&FieldValue>) -> Column {
    Column {
        name: name.into(),
        database_type: field.map_or("null", |field| field.kind).into(),
        precision: None,
        scale: None,
        timezone: None,
        nullable: None,
    }
}

impl MongoStore {
    pub(crate) async fn command(&mut self, database: &str, command: Document) -> Result<Document> {
        let mut command = command;
        command.insert("$db", database);
        let server = self.server.clone();
        let channel = self.channel().await?;
        match channel.send(&server.endpoint, &command).await? {
            wire::Answer::Reply(reply) => reply,
            wire::Answer::Broken(error) => {
                self.drop_channel();
                Err(error)
            }
        }
        .map_err(|error| self.explained(error))
    }

    fn explained(&self, error: DriverError) -> DriverError {
        if has_code(&error, UNAUTHORIZED) && self.server.login.user.is_empty() {
            return DriverError {
                kind: ErrorKind::Authentication,
                message: "This server needs a username and a password.".into(),
                ..error
            };
        }
        error
    }

    pub(crate) async fn batch(&mut self, database: &str, command: Document) -> Result<Batch> {
        batch(self.command(database, command).await?)
    }

    pub(crate) async fn next_batch(&mut self, cursor: Cursor) -> Result<Batch> {
        let command = doc! { "getMore": cursor.id, "collection": &cursor.collection };
        self.batch(&cursor.database, command).await
    }

    pub(crate) async fn close_cursor(&mut self, cursor: Option<Cursor>) -> Result<()> {
        let Some(cursor) = cursor else {
            return Ok(());
        };
        let command = doc! { "killCursors": &cursor.collection, "cursors": [cursor.id] };
        self.command(&cursor.database, command).await.map(drop)
    }

    pub(crate) async fn all(&mut self, database: &str, command: Document) -> Result<Vec<Document>> {
        let mut batch = self.batch(database, command).await?;
        let mut documents = batch.documents;
        while let Some(cursor) = batch.next {
            if documents.len() > choscordb_driver_api::MAX_CATALOG_OBJECTS {
                self.close_cursor(Some(cursor)).await?;
                return Err(choscordb_driver_api::catalog_limit());
            }
            batch = self.next_batch(cursor).await?;
            documents.append(&mut batch.documents);
        }
        Ok(documents)
    }

    async fn stream(
        &mut self,
        database: &str,
        mut command: Document,
        output: &mut Output,
    ) -> Result<()> {
        if command.contains_key("find") && !command.contains_key("batchSize") {
            command.insert("batchSize", FIRST_BATCH);
        }
        let mut rows = DocumentRows::new::<Self>();
        let mut batch = self.batch(database, command).await?;
        loop {
            let documents = batch.documents.into_iter().map(fields).collect();
            rows.push(documents, batch.next.is_some(), output).await?;
            match batch.next {
                Some(cursor) => batch = self.next_batch(cursor).await?,
                None => return Ok(()),
            }
        }
    }

    async fn changed(
        &mut self,
        database: &str,
        command: Document,
        output: &mut Output,
    ) -> Result<()> {
        let reply = self.command(database, command).await?;
        let matched = count(&reply, "n");
        let modified = reply.contains_key("nModified").then(|| {
            let inserted = reply.get_array("upserted").map_or(0, Vec::len) as u64;
            count(&reply, "nModified") + inserted
        });
        output.affected(modified.unwrap_or(matched))?;
        if let Some(modified) = modified.filter(|modified| *modified != matched) {
            output.warn(format!(
                "{matched} documents matched the filter and {modified} changed."
            ))?;
        }
        Ok(())
    }

    pub(crate) async fn perform(&mut self, step: Step, output: &mut Output) -> Result<()> {
        let database = step.database.unwrap_or_else(|| self.database.clone());
        match step.answer {
            Answer::Batches => return self.stream(&database, step.command, output).await,
            Answer::Changed => return self.changed(&database, step.command, output).await,
            Answer::Rows => {
                let mut documents = self.all(&database, step.command).await?;
                documents.sort_by_cached_key(|document| {
                    document.get_str("name").unwrap_or_default().to_owned()
                });
                return documents_table(documents, output).await;
            }
            Answer::Count => {
                let documents = self.all(&database, step.command).await?;
                let count = documents.first().map_or(0, |document| count(document, "n"));
                let count = Bson::Int64(i64::try_from(count).unwrap_or(i64::MAX));
                return values_table("count", vec![count], output).await;
            }
            _ => {}
        }
        let mut reply = self.command(&database, step.command).await?;
        match step.answer {
            Answer::Field(name) => match reply.remove(name) {
                Some(Bson::Document(document)) => documents_table(vec![document], output).await,
                Some(Bson::Null) | None => output.begin(vec![value_column(name, None)]),
                Some(value) => values_table(name, vec![value], output).await,
            },
            Answer::List(name) => match reply.remove(name) {
                Some(Bson::Array(values)) => list_table(values, output).await,
                _ => Err(unreadable(NAME)),
            },
            Answer::Whole => {
                for name in ["$clusterTime", "operationTime"] {
                    reply.remove(name);
                }
                documents_table(vec![reply], output).await
            }
            _ => Ok(()),
        }
    }
}

pub(crate) fn count(reply: &Document, name: &str) -> u64 {
    whole(reply.get(name))
        .and_then(|count| u64::try_from(count).ok())
        .unwrap_or_default()
}

async fn documents_table(documents: Vec<Document>, output: &mut Output) -> Result<()> {
    let documents = documents.into_iter().map(fields).collect();
    DocumentRows::new::<MongoStore>()
        .push(documents, false, output)
        .await
}

async fn list_table(values: Vec<Bson>, output: &mut Output) -> Result<()> {
    let documents: Vec<Document> = values
        .iter()
        .filter_map(|value| value.as_document().cloned())
        .collect();
    if !documents.is_empty() && documents.len() == values.len() {
        return documents_table(documents, output).await;
    }
    values_table(VALUE, values, output).await
}

async fn values_table(name: &str, values: Vec<Bson>, output: &mut Output) -> Result<()> {
    let documents = values
        .into_iter()
        .map(|value| vec![(name.to_owned(), field_value(value))])
        .collect::<Vec<_>>();
    if documents.is_empty() {
        return output
            .table(vec![value_column(name, None)], Vec::<Row>::new())
            .await;
    }
    DocumentRows::new::<MongoStore>()
        .push(documents, false, output)
        .await
}
