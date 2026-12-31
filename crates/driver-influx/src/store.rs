use crate::{
    connect::{Generation, Influx, path, unknown_database},
    reply::{Record, Statement, Table, json, statements, tables, typed, untyped},
};
use async_trait::async_trait;
use choscordb_driver_api::{DatabaseList, Result, Value};
use choscordb_nosql::{
    Http, HttpReply, Method, Output, SeriesColumn, Store,
    error::{invalid, unsupported},
};
use choscordb_sql_language::{InfluxStatement, influx_name, needs_influxql, parse_influx};
use std::sync::Arc;

const JSON: &str = "application/json";
const TEXT: &str = "text/plain; charset=utf-8";
const FORM: &str = "application/x-www-form-urlencoded";
const NO_DATABASE: &str = "Choose a database first with USE \"name\".";

pub struct InfluxStore {
    pub(crate) server: Arc<Influx>,
    http: Http,
    pub(crate) generation: Generation,
    database: String,
    pub(crate) reading: Option<Vec<SeriesColumn>>,
}

impl InfluxStore {
    pub(crate) fn new(server: Arc<Influx>, http: Http, generation: Generation) -> Self {
        Self {
            server,
            http,
            generation,
            database: String::new(),
            reading: None,
        }
    }

    pub(crate) async fn influxql(&mut self, database: &str, statement: &str) -> Result<HttpReply> {
        self.ask(&[("db", database), ("q", statement)]).await
    }

    pub(crate) async fn exact(&mut self, database: &str, statement: &str) -> Result<HttpReply> {
        let reply = self
            .ask(&[("db", database), ("q", statement), ("epoch", "ns")])
            .await?;
        statements(&self.server.endpoint, &reply)?;
        Ok(reply)
    }

    async fn ask(&mut self, parameters: &[(&str, &str)]) -> Result<HttpReply> {
        let form = path("", parameters);
        let form = form.trim_start_matches('?').as_bytes();
        self.server
            .send(&mut self.http, Method::POST, "/query", (FORM, form))
            .await
    }

    pub(crate) async fn query(
        &mut self,
        database: &str,
        statement: &str,
    ) -> Result<Vec<Statement>> {
        let reply = self.influxql(database, statement).await?;
        statements(&self.server.endpoint, &reply)
    }

    pub(crate) async fn names(&mut self, database: &str, statement: &str) -> Result<Vec<String>> {
        let found = self.query(database, statement).await?;
        found
            .into_iter()
            .flat_map(|statement| statement.series)
            .flat_map(|series| series.values)
            .map(|row| match row.into_iter().next() {
                Some(serde_json::Value::String(name)) => Ok(name),
                _ => Err(self.server.endpoint.unreadable()),
            })
            .collect()
    }

    pub(crate) async fn enter(&mut self, database: String) -> Result<()> {
        if !self.names("", "SHOW DATABASES").await?.contains(&database) {
            return Err(unknown_database(&database));
        }
        self.database = database;
        Ok(())
    }

    pub(crate) fn current(&self) -> Result<String> {
        if self.database.is_empty() {
            return Err(invalid(NO_DATABASE));
        }
        Ok(self.database.clone())
    }

    async fn records(&mut self, database: &str, statement: &str) -> Result<Vec<Record>> {
        let sent = serde_json::json!({ "db": database, "q": statement, "format": "json" });
        let reply = self
            .server
            .send(
                &mut self.http,
                Method::POST,
                "/api/v3/query_sql",
                (JSON, sent.to_string().as_bytes()),
            )
            .await?;
        json(&self.server.endpoint, &reply)
    }

    async fn sql(&mut self, statement: &str) -> Result<Table> {
        let database = self.current()?;
        let statement = statement.trim().trim_end_matches(';');
        let first = statement.split_whitespace().next().unwrap_or_default();
        let described = ["SELECT", "WITH"]
            .iter()
            .any(|word| first.eq_ignore_ascii_case(word));
        if !described {
            return Ok(untyped(self.records(&database, statement).await?));
        }
        let shape = self
            .records(&database, &format!("DESCRIBE {statement}"))
            .await?;
        let columns = untyped(shape)
            .rows
            .into_iter()
            .map(|row| match <[Value; 3]>::try_from(row) {
                Ok([Value::Text(name), Value::Text(kind), _]) => Ok((name, kind)),
                _ => Err(self.server.endpoint.unreadable()),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(typed(&columns, self.records(&database, statement).await?))
    }

    async fn show(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        if self.generation == Generation::Sql && !needs_influxql(statement) {
            let table = self.sql(statement).await?;
            return output.table(table.columns, table.rows).await;
        }
        let database = self.database.clone();
        let found = self.query(&database, statement).await?;
        for one in found {
            let partial = one.partial || one.series.iter().any(|series| series.partial);
            for table in tables(&one.series) {
                output.table(table.columns, table.rows).await?;
            }
            for message in one.messages {
                output.warn(message.text)?;
            }
            if partial {
                output.warn("The server returned only a part of the result.")?;
            }
        }
        Ok(())
    }

    pub(crate) async fn insert(&mut self, line: &str) -> Result<()> {
        if line.is_empty() {
            return Err(invalid(
                "Enter the point in line protocol, for example INSERT weather,city=Hue temperature=31.5",
            ));
        }
        let target = path("/write", &[("db", &self.current()?), ("precision", "ns")]);
        self.server
            .send(
                &mut self.http,
                Method::POST,
                &target,
                (TEXT, line.as_bytes()),
            )
            .await
            .map(drop)
    }

    pub(crate) async fn drop_measurement(
        &mut self,
        database: &str,
        measurement: &str,
    ) -> Result<()> {
        if self.generation == Generation::Sql {
            let target = path(
                "/api/v3/configure/table",
                &[("db", database), ("table", measurement)],
            );
            return self
                .server
                .send(&mut self.http, Method::DELETE, &target, (TEXT, b""))
                .await
                .map(drop);
        }
        let statement = format!("DROP MEASUREMENT {}", influx_name(measurement));
        self.query(database, &statement).await.map(drop)
    }
}

#[async_trait]
impl Store for InfluxStore {
    fn is_lost(&self) -> bool {
        self.http.is_lost()
    }

    async fn stop(&mut self) -> Result<()> {
        self.http.stop();
        self.ping().await
    }

    async fn ping(&mut self) -> Result<()> {
        self.server
            .send(&mut self.http, Method::GET, "/ping", (TEXT, b""))
            .await
            .map(drop)
    }

    async fn databases(&mut self) -> Result<DatabaseList> {
        let mut names = self.names("", "SHOW DATABASES").await?;
        names.sort_by_key(|name| (name.starts_with('_'), name.clone()));
        choscordb_driver_api::named_database_list(names, self.database.clone())
    }

    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        match parse_influx(statement) {
            InfluxStatement::Use(database) => self.enter(database).await,
            InfluxStatement::Insert(line) => {
                self.insert(&line).await?;
                output.affected(line.lines().filter(|line| !line.trim().is_empty()).count() as u64)
            }
            InfluxStatement::Drop {
                database,
                measurement,
            } => {
                let database = match database {
                    Some(database) => database,
                    None => self.current()?,
                };
                self.drop_measurement(&database, &measurement).await
            }
            InfluxStatement::Delete {
                database,
                statement,
            } => {
                let database = match database {
                    Some(database) => database,
                    None => self.current()?,
                };
                self.query(&database, &statement).await.map(drop)
            }
            InfluxStatement::Query => self.show(statement, output).await,
        }
    }

    async fn write(&mut self, _statement: &str) -> Result<u64> {
        Err(unsupported("The points of InfluxDB cannot be edited here."))
    }
}
