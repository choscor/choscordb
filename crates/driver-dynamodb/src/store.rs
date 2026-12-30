use crate::{
    connect::{CONDITION, Dynamo},
    value::document,
};
use async_trait::async_trait;
use choscordb_driver_api::{DatabaseList, Result};
use choscordb_nosql::{Document, DocumentRows, Http, Output, Store, error::invalid};
use choscordb_sql_language::{PartiQlStatement, parse_partiql};
use serde_json::{Value as Json, json};
use std::sync::Arc;

const PAGE: u64 = 1000;

pub struct DynamoStore {
    server: Arc<Dynamo>,
    http: Http,
    pub(crate) region: String,
}

pub(crate) struct Items {
    pub(crate) documents: Vec<Document>,
    next: Option<Json>,
}

fn starts(statement: &str, word: &str) -> bool {
    statement
        .split_whitespace()
        .next()
        .is_some_and(|first| first.eq_ignore_ascii_case(word))
}

impl DynamoStore {
    pub(crate) fn new(server: Arc<Dynamo>, http: Http, region: String) -> Self {
        Self {
            server,
            http,
            region,
        }
    }

    pub(crate) fn unreadable(&self) -> choscordb_driver_api::DriverError {
        self.server.endpoint.unreadable()
    }

    pub(crate) async fn call(&mut self, operation: &str, body: &Json) -> Result<Json> {
        self.server.call(&mut self.http, operation, body).await
    }

    pub(crate) fn items(&self, answer: &Json) -> Result<Vec<Document>> {
        answer
            .get("Items")
            .and_then(Json::as_array)
            .ok_or_else(|| self.unreadable())?
            .iter()
            .map(|item| document(item).ok_or_else(|| self.unreadable()))
            .collect()
    }

    pub(crate) async fn execute(
        &mut self,
        statement: &str,
        limit: Option<u64>,
        next: Option<Json>,
    ) -> Result<Items> {
        let mut body = json!({ "Statement": statement });
        if let Some(fields) = body.as_object_mut() {
            if starts(statement, "SELECT") {
                fields.insert("Limit".into(), limit.unwrap_or(PAGE).clamp(1, PAGE).into());
            }
            if let Some(next) = next {
                fields.insert("NextToken".into(), next);
            }
        }
        let mut answer = self.call("ExecuteStatement", &body).await?;
        Ok(Items {
            documents: self.items(&answer)?,
            next: answer
                .get_mut("NextToken")
                .map(Json::take)
                .filter(|next| !next.is_null()),
        })
    }

    async fn create_table(&mut self, definition: &str) -> Result<()> {
        let definition: Json = serde_json::from_str(definition).map_err(|error| {
            invalid(format!(
                "The definition of the table is not valid JSON: {error}."
            ))
        })?;
        self.call("CreateTable", &definition).await.map(drop)
    }

    async fn drop_table(&mut self, table: &str) -> Result<()> {
        self.call("DeleteTable", &json!({ "TableName": table }))
            .await
            .map(drop)
    }
}

#[async_trait]
impl Store for DynamoStore {
    fn is_lost(&self) -> bool {
        self.http.is_lost()
    }

    async fn stop(&mut self) -> Result<()> {
        self.http.stop();
        self.ping().await
    }

    async fn ping(&mut self) -> Result<()> {
        self.call("ListTables", &json!({ "Limit": 1 }))
            .await
            .map(drop)
    }

    async fn databases(&mut self) -> Result<DatabaseList> {
        choscordb_driver_api::named_database_list(vec![self.region.clone()], self.region.clone())
    }

    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        let (text, limit) = match parse_partiql(statement) {
            PartiQlStatement::CreateTable(definition) => {
                return self.create_table(&definition).await;
            }
            PartiQlStatement::DropTable(table) => return self.drop_table(&table).await,
            PartiQlStatement::Run { text, limit } => (text, limit),
        };
        let mut left = limit;
        let mut rows = DocumentRows::new::<Self>();
        let mut next = None;
        let reads = starts(&text, "SELECT") || starts(&text, "EXISTS");
        loop {
            let mut found = self.execute(&text, left, next).await?;
            if let Some(left) = left.as_mut() {
                found
                    .documents
                    .truncate(usize::try_from(*left).unwrap_or(usize::MAX));
                *left -= found.documents.len() as u64;
            }
            next = found.next;
            let more = next.is_some() && left != Some(0);
            if reads || !found.documents.is_empty() {
                rows.push(found.documents, more, output).await?;
            }
            if !more {
                break;
            }
        }
        if starts(&text, "INSERT") || starts(&text, "UPDATE") {
            output.affected(1)?;
        }
        Ok(())
    }

    async fn write(&mut self, statement: &str) -> Result<u64> {
        match self.execute(statement, None, None).await {
            Ok(_) if starts(statement, "INSERT") => Ok(1),
            Ok(found) => Ok(found.documents.len() as u64),
            Err(error) if error.vendor_code.as_deref() == Some(CONDITION) => Ok(0),
            Err(error) => Err(error),
        }
    }
}
