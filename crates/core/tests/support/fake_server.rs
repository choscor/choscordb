use async_trait::async_trait;
use choscordb_driver_api::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

pub type Tables = BTreeMap<String, u64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Refused,
    LostBefore,
    LostAfter,
    Cancelled,
    LosesOneRow,
}

#[derive(Default)]
pub struct Server {
    pub tables: Tables,
    before: Option<Tables>,
    pub lost: bool,
    pub steps: Vec<String>,
    pub faults: Vec<(usize, Fault)>,
    pub cancel: bool,
    pub script: Option<BackupScript>,
}

pub type Shared = Arc<Mutex<Server>>;

pub struct FakeDriver {
    pub id: &'static str,
    pub server: Shared,
}
struct Session(Shared);
struct Cancel;
struct Cursor(Vec<Row>);

fn lost() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "The server closed the connection.")
}

fn refused() -> DriverError {
    DriverError::new(ErrorKind::Query, "The server refused the statement.")
}

fn name_after<'a>(sql: &'a str, words: &str) -> Option<&'a str> {
    let rest = &sql[sql.find(words)? + words.len()..];
    let name = rest.split([' ', '(']).next()?;
    Some(name.trim_matches(['"', '`', '[', ']', '\'']))
}

impl Server {
    fn lose(&mut self) -> DriverError {
        self.lost = true;
        if let Some(before) = self.before.take() {
            self.tables = before;
        }
        lost()
    }

    fn step(&mut self, sql: &str) -> Result<Vec<Row>> {
        if self.lost {
            return Err(lost());
        }
        let number = self.steps.len();
        self.steps.push(sql.to_owned());
        let fault = self.faults.iter().find(|(at, _)| *at == number);
        match fault.map(|(_, fault)| *fault) {
            Some(Fault::Refused) => Err(refused()),
            Some(Fault::LostBefore) => Err(self.lose()),
            Some(Fault::LostAfter) => {
                self.apply(sql)?;
                Err(self.lose())
            }
            Some(Fault::Cancelled) => {
                self.cancel = true;
                self.apply(sql)
            }
            Some(Fault::LosesOneRow) => {
                let answer = self.apply(sql);
                if let Some(name) = name_after(sql, "INSERT INTO ") {
                    *self.tables.get_mut(name).ok_or_else(refused)? -= 1;
                }
                answer
            }
            None => self.apply(sql),
        }
    }

    fn apply(&mut self, sql: &str) -> Result<Vec<Row>> {
        match sql {
            "COMMIT" => self.before = None,
            "ROLLBACK" => {
                if let Some(before) = self.before.take() {
                    self.tables = before;
                }
            }
            _ if sql.contains("@@SESSION") => {
                let text = |text: &str| Value::Text(text.into());
                return Ok(vec![vec![text("SYSTEM"), text("ANSI"), Value::Integer(1)]]);
            }
            _ if sql.contains("NLS_CHARACTERSET") => {
                return Ok(vec![vec![Value::Text("AL32UTF8".into())]]);
            }
            _ if sql.starts_with("SET ") => {}
            _ if sql.contains("INSERT INTO ") => {
                let name = name_after(sql, "INSERT INTO ").unwrap_or_default();
                let inserts = sql.matches("INSERT INTO ").count();
                let rows = (inserts + sql.matches("), (").count()) as u64;
                *self.tables.get_mut(name).ok_or_else(refused)? += rows;
            }
            _ if sql.starts_with("BEGIN") => self.before = Some(self.tables.clone()),
            _ if sql.contains("snapshot_isolation_state") => {
                return Ok(vec![vec![Value::Integer(1), Value::Integer(2)]]);
            }
            _ if ["DB_NAME()", "currentDatabase()", "CURRENT_SCHEMA"]
                .iter()
                .any(|scope| sql.contains(scope)) =>
            {
                return Ok(vec![vec![Value::Text("SHOP".into())]]);
            }
            _ if sql.starts_with("TAKEN ") => {
                let name = name_after(sql, "TAKEN ").unwrap_or_default();
                let found = self.tables.contains_key(name);
                return Ok(found.then(|| vec![Value::Integer(1)]).into_iter().collect());
            }
            _ if sql.starts_with("CREATE ") => {
                let name = sql.split([' ', '(']).nth(2).unwrap_or_default();
                let name = name.trim_matches(['"', '`']);
                if self.tables.insert(name.into(), 0).is_some() {
                    return Err(refused());
                }
            }
            _ if sql.starts_with("DROP ") => {
                let name = sql.split(' ').nth(2).unwrap_or_default();
                let name = name.trim_matches(['"', '`']);
                self.tables.remove(name).ok_or_else(refused)?;
            }
            _ if sql.starts_with("SELECT") => {
                let name = name_after(sql, "FROM ").unwrap_or_default();
                let rows = *self.tables.get(name).ok_or_else(refused)?;
                if sql.starts_with("SELECT \"") {
                    return Ok((0..rows as i64)
                        .map(|id| vec![Value::Integer(id)])
                        .collect());
                }
                return Ok(vec![vec![Value::Integer(rows as i64)]]);
            }
            _ if sql.starts_with("ALTER TABLE ") => {}
            _ => panic!("unexpected statement {sql}"),
        }
        Ok(Vec::new())
    }
}

#[async_trait]
impl CancelHandle for Cancel {
    async fn cancel(&self) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl DatabaseDriver for FakeDriver {
    fn id(&self) -> &'static str {
        self.id
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
        Ok(Box::new(Session(self.server.clone())))
    }
}

impl Session {
    async fn step(&mut self, sql: &str) -> Result<Vec<Row>> {
        let answer = self.0.lock().unwrap().step(sql);
        while self.0.lock().unwrap().cancel {
            tokio::time::sleep(Duration::from_micros(200)).await;
        }
        answer
    }
}

#[async_trait]
impl Connection for Session {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Cancel)
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        let server = self.0.lock().unwrap();
        Ok(Some(server.before.is_some()))
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        Ok(Box::new(Cursor(self.step(sql).await?)))
    }
    async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        Ok(Vec::new())
    }
    async fn backup_script(&mut self) -> Result<BackupScript> {
        self.step("SET SCRIPT").await?;
        let script = self.0.lock().unwrap().script.clone();
        script.map_or_else(BackupScript::unsupported, Ok)
    }
    async fn copy_script(&mut self, objects: &[ObjectId]) -> Result<BackupScript> {
        let mut script = self.backup_script().await?;
        script.objects.retain(|object| {
            let mut chosen = objects.iter();
            chosen.any(|chosen| chosen.0.ends_with(&format!(":{}", object.label)))
        });
        Ok(script)
    }
    async fn read_records(&mut self, source: &str, after: Option<String>) -> Result<RecordChunk> {
        let first: usize = after.map_or(0, |after| after.parse().unwrap());
        let rows = self.step(&format!("SELECT \"id\" FROM {source}")).await?;
        let end = rows.len().min(first + 2);
        let values: Vec<_> = (first..end).map(|id| format!("({id})")).collect();
        Ok(RecordChunk {
            step: format!("INSERT INTO {source} (id) VALUES {}", values.join(", ")),
            records: values.len() as u64,
            next: (end < rows.len()).then(|| end.to_string()),
        })
    }
    async fn backup_step(&mut self, step: &str) -> Result<Option<String>> {
        let rows = self.step(step).await?;
        Ok(rows.first().map(|row| match row.first() {
            Some(Value::Integer(number)) => number.to_string(),
            other => panic!("unexpected value {other:?}"),
        }))
    }
    async fn keep_restored(&mut self) -> Result<()> {
        self.step("SET KEEP").await.map(drop)
    }
    async fn commit(&mut self) -> Result<()> {
        self.step("COMMIT").await.map(|_| ())
    }
    async fn rollback(&mut self) -> Result<()> {
        self.step("ROLLBACK").await.map(|_| ())
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl ResultCursor for Cursor {
    fn columns(&self) -> &[Column] {
        &[]
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary::default()
    }
    async fn fetch_page_bounded(&mut self, _: PageSize, _: usize) -> Result<ResultPage> {
        Ok(ResultPage {
            index: 0,
            rows: std::mem::take(&mut self.0),
            has_more: false,
        })
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}
