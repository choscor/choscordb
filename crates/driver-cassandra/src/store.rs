use crate::{
    connect::{CqlServer, Flavor},
    frame::{Answer, Cells, Channel, ResultColumn, Rows, long_text, request},
    transfer::Reading,
};
use async_trait::async_trait;
use choscordb_driver_api::{Column, DatabaseList, DriverError, ErrorKind, Result, Value};
use choscordb_nosql::{
    Output, Store,
    error::{invalid, lost},
    quote,
};
use choscordb_sql_language::cql_consistency;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

const APPLIED: &str = "[applied]";
const FETCHED: usize = 1000;
const AT_ONCE: usize = 128;
const UNPREPARED: i32 = 0x2500;
const NOT_KEPT: &str = "The server did not keep the statement that writes the rows.";
const LOCAL_QUORUM: u16 = 0x0006;
const CONSISTENCY: [(&str, u16); 11] = [
    ("ANY", 0x0000),
    ("ONE", 0x0001),
    ("TWO", 0x0002),
    ("THREE", 0x0003),
    ("QUORUM", 0x0004),
    ("ALL", 0x0005),
    ("LOCAL_QUORUM", LOCAL_QUORUM),
    ("EACH_QUORUM", 0x0007),
    ("SERIAL", 0x0008),
    ("LOCAL_SERIAL", 0x0009),
    ("LOCAL_ONE", 0x000A),
];

pub struct CqlStore<F> {
    server: Arc<CqlServer<F>>,
    channel: Option<Channel>,
    pub(crate) keyspace: String,
    consistency: u16,
    prepared: HashMap<String, Vec<u8>>,
    pub(crate) expiring: HashSet<String>,
    pub(crate) shared_types: HashSet<String>,
    pub(crate) reading: Option<Reading>,
}

pub(crate) fn failure(code: i32, message: String) -> DriverError {
    let kind = match code {
        0x0100 => ErrorKind::Authentication,
        0x1000..=0x1003 => ErrorKind::ResourceLimit,
        0x1100 | 0x1200 => ErrorKind::Timeout,
        _ => ErrorKind::Query,
    };
    DriverError::new(kind, message).with_code(format!("{code:04X}"))
}

fn consistency_column() -> Column {
    Column {
        name: "consistency".into(),
        database_type: "text".into(),
        precision: None,
        scale: None,
        timezone: None,
        nullable: Some(false),
    }
}

pub(crate) struct Page<'a> {
    pub(crate) after: Option<&'a [u8]>,
    pub(crate) count: usize,
}

fn query(statement: &str, consistency: u16, page: &Page<'_>) -> Vec<u8> {
    const PAGE_SIZE: u8 = 0x04;
    const PAGING_STATE: u8 = 0x08;
    let mut body = Vec::new();
    long_text(statement.as_bytes(), &mut body);
    body.extend(consistency.to_be_bytes());
    body.push(PAGE_SIZE | page.after.map_or(0, |_| PAGING_STATE));
    body.extend(i32::try_from(page.count).unwrap_or(i32::MAX).to_be_bytes());
    if let Some(state) = page.after {
        long_text(state, &mut body);
    }
    body
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Bound {
    Unset,
    Bytes(Vec<u8>),
}

fn execution(id: &[u8], consistency: u16, row: &[Bound]) -> Vec<u8> {
    const VALUES: u8 = 0x01;
    const UNSET: i32 = -2;
    let mut body = (id.len() as u16).to_be_bytes().to_vec();
    body.extend(id);
    body.extend(consistency.to_be_bytes());
    body.push(VALUES);
    body.extend((row.len() as u16).to_be_bytes());
    for value in row {
        match value {
            Bound::Unset => body.extend(UNSET.to_be_bytes()),
            Bound::Bytes(bytes) => long_text(bytes, &mut body),
        }
    }
    body
}

impl<F: Flavor> CqlStore<F> {
    pub(crate) fn new(server: Arc<CqlServer<F>>, channel: Channel) -> Self {
        Self {
            server,
            channel: Some(channel),
            keyspace: String::new(),
            consistency: LOCAL_QUORUM,
            prepared: HashMap::new(),
            expiring: HashSet::new(),
            shared_types: HashSet::new(),
            reading: None,
        }
    }

    pub(crate) fn unreadable(&self) -> DriverError {
        self.server.endpoint.unreadable()
    }

    async fn send(&mut self, opcode: u8, body: &[u8]) -> Result<(Answer, Vec<String>)> {
        self.send_for(opcode, body, Cells::Shown).await
    }

    async fn send_for(
        &mut self,
        opcode: u8,
        body: &[u8],
        cells: Cells,
    ) -> Result<(Answer, Vec<String>)> {
        let channel = self
            .channel
            .as_mut()
            .ok_or_else(|| lost(CqlServer::<F>::label()))?;
        let answer = channel
            .send(&self.server.endpoint, (opcode, body), cells)
            .await;
        if answer.is_err() {
            self.channel = None;
        }
        match answer? {
            (Answer::Failure { code, message }, _) => Err(failure(code, message)),
            answered => Ok(answered),
        }
    }

    pub(crate) async fn page(
        &mut self,
        statement: &str,
        page: Page<'_>,
    ) -> Result<(Answer, Vec<String>)> {
        let body = query(statement, self.consistency, &page);
        self.send(request::QUERY, &body).await
    }

    pub(crate) async fn raw_rows(&mut self, statement: &str, page: Page<'_>) -> Result<Rows> {
        let body = query(statement, self.consistency, &page);
        match self.send_for(request::QUERY, &body, Cells::Raw).await? {
            (Answer::Rows(rows), _) => Ok(rows),
            _ => Err(self.unreadable()),
        }
    }

    pub(crate) async fn execute_all(&mut self, statement: &str, rows: &[Vec<Bound>]) -> Result<()> {
        for rows in rows.chunks(AT_ONCE) {
            let rows: Vec<_> = rows.iter().collect();
            let forgotten = self.execute_once(statement, &rows).await?;
            if forgotten.is_empty() {
                continue;
            }
            self.prepared.remove(statement);
            let forgotten = self.execute_once(statement, &forgotten).await?;
            if !forgotten.is_empty() {
                return Err(DriverError::new(ErrorKind::ResourceLimit, NOT_KEPT));
            }
        }
        Ok(())
    }

    async fn prepared_id(&mut self, statement: &str) -> Result<Vec<u8>> {
        if let Some(id) = self.prepared.get(statement) {
            return Ok(id.clone());
        }
        let (id, _) = self.prepare(statement).await?;
        self.prepared.insert(statement.to_owned(), id.clone());
        Ok(id)
    }

    async fn execute_once<'a>(
        &mut self,
        statement: &str,
        rows: &[&'a Vec<Bound>],
    ) -> Result<Vec<&'a Vec<Bound>>> {
        let id = self.prepared_id(statement).await?;
        let bodies: Vec<_> = rows
            .iter()
            .map(|row| execution(&id, self.consistency, row))
            .collect();
        let channel = self
            .channel
            .as_mut()
            .ok_or_else(|| lost(CqlServer::<F>::label()))?;
        let answers = channel
            .send_all(&self.server.endpoint, request::EXECUTE, &bodies)
            .await;
        if answers.is_err() {
            self.channel = None;
        }
        let mut forgotten = Vec::new();
        for (row, answer) in rows.iter().zip(answers?) {
            match answer {
                Answer::Failure { code, .. } if code == UNPREPARED => forgotten.push(*row),
                Answer::Failure { code, message } => return Err(failure(code, message)),
                _ => {}
            }
        }
        Ok(forgotten)
    }

    pub(crate) async fn all(&mut self, statement: &str) -> Result<Rows> {
        let mut found = Rows::default();
        loop {
            let page = Page {
                after: found.next.as_deref(),
                count: FETCHED,
            };
            let (Answer::Rows(rows), _) = self.page(statement, page).await? else {
                return Err(self.unreadable());
            };
            found.columns = rows.columns;
            found.rows.extend(rows.rows);
            found.next = rows.next;
            if found.next.is_none() {
                return Ok(found);
            }
        }
    }

    pub(crate) async fn texts(&mut self, statement: &str) -> Result<Vec<String>> {
        let found = self.all(statement).await?;
        found
            .rows
            .into_iter()
            .map(|row| match row.into_iter().next() {
                Some(Value::Text(text)) => Ok(text),
                _ => Err(self.unreadable()),
            })
            .collect()
    }

    pub(crate) async fn enter(&mut self, keyspace: &str) -> Result<()> {
        let page = Page {
            after: None,
            count: 1,
        };
        match self.page(&format!("USE {}", quote(keyspace)), page).await? {
            (Answer::Keyspace(name), _) => {
                self.keyspace = name;
                Ok(())
            }
            _ => Err(self.unreadable()),
        }
    }

    async fn prepare(&mut self, statement: &str) -> Result<(Vec<u8>, Vec<ResultColumn>)> {
        let mut body = Vec::new();
        long_text(statement.as_bytes(), &mut body);
        match self.send(request::PREPARE, &body).await? {
            (Answer::Prepared(id, columns), _) => Ok((id, columns)),
            _ => Err(self.unreadable()),
        }
    }

    pub(crate) async fn result_columns(&mut self, statement: &str) -> Result<Vec<ResultColumn>> {
        Ok(self.prepare(statement).await?.1)
    }

    fn consistency_name(&self) -> &'static str {
        CONSISTENCY
            .iter()
            .find(|(_, code)| *code == self.consistency)
            .map_or("", |(name, _)| *name)
    }

    fn choose_consistency(&mut self, level: &str) -> Result<()> {
        let chosen = CONSISTENCY
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(level));
        let Some((_, code)) = chosen else {
            let names: Vec<_> = CONSISTENCY.iter().map(|(name, _)| *name).collect();
            return Err(invalid(format!(
                "{level} is not a consistency level. Use one of {}.",
                names.join(", ")
            )));
        };
        self.consistency = *code;
        Ok(())
    }
}

#[async_trait]
impl<F: Flavor> Store for CqlStore<F> {
    fn is_lost(&self) -> bool {
        self.channel.is_none()
    }

    async fn stop(&mut self) -> Result<()> {
        self.channel = None;
        self.prepared.clear();
        self.channel = Some(self.server.signed_in().await?);
        if !self.keyspace.is_empty() {
            let keyspace = self.keyspace.clone();
            self.enter(&keyspace).await?;
        }
        Ok(())
    }

    async fn ping(&mut self) -> Result<()> {
        self.send(request::OPTIONS, &[]).await.map(drop)
    }

    async fn databases(&mut self) -> Result<DatabaseList> {
        let mut names = self
            .texts("SELECT keyspace_name FROM system_schema.keyspaces")
            .await?;
        names.sort_by_key(|name| (name.starts_with("system"), name.clone()));
        choscordb_driver_api::named_database_list(names, self.keyspace.clone())
    }

    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        if let Some(level) = cql_consistency(statement) {
            if !level.is_empty() {
                self.choose_consistency(level)?;
            }
            let row = vec![Value::Text(self.consistency_name().into())];
            return output.table(vec![consistency_column()], vec![row]).await;
        }
        let mut next: Option<Vec<u8>> = None;
        let mut begun = false;
        loop {
            let page = Page {
                after: next.as_deref(),
                count: FETCHED,
            };
            let (answer, warnings) = self.page(statement, page).await?;
            match answer {
                Answer::Rows(found) => {
                    if !begun {
                        begun = true;
                        output.begin(found.columns.iter().map(ResultColumn::shown).collect())?;
                    }
                    output.rows(found.rows).await?;
                    next = found.next;
                }
                Answer::Keyspace(name) => self.keyspace = name,
                _ => {}
            }
            for warning in warnings {
                output.warn(warning)?;
            }
            if next.is_none() {
                return Ok(());
            }
        }
    }

    async fn write(&mut self, statement: &str) -> Result<u64> {
        let found = self.all(statement).await?;
        let applied = found
            .columns
            .iter()
            .position(|column| column.name == APPLIED)
            .and_then(|index| found.rows.first()?.get(index));
        match applied {
            Some(Value::Bool(applied)) => Ok(u64::from(*applied)),
            _ => Err(self.unreadable()),
        }
    }
}
