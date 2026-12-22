use crate::error::invalid;
use crate::session::Db;
use crate::value::{Kind, cell, columns, kind, wire_bytes};
use choscordb_driver_api::{
    DriverError, ErrorKind, Result, ResultSpool, SPOOL_BATCH_BYTES, SPOOL_BATCH_ROWS,
};
use choscordb_sql_language::tsql_batches;
use mssql_tds::connection::tds_client::{ResultSet, StatementResult};
use std::sync::Arc;

const MAX_RESULT_SETS: usize = 64;
const MAX_MESSAGES: usize = 100;
const CONTEXT_MESSAGES: [u32; 2] = [5701, 5703];

pub(crate) struct Request {
    pub(crate) sql: String,
    pub(crate) auto_commit: bool,
    pub(crate) max_schema_bytes: usize,
    pub(crate) results: Arc<ResultSpool>,
}

#[derive(Default)]
struct Pending {
    affected: Option<u64>,
    messages: Vec<String>,
}

impl Pending {
    fn gather(&mut self, db: &mut Db) {
        for message in db.client.take_info_messages() {
            if CONTEXT_MESSAGES.contains(&message.number) || self.messages.len() > MAX_MESSAGES {
                continue;
            }
            self.messages.push(if self.messages.len() == MAX_MESSAGES {
                format!("The server sent more than {MAX_MESSAGES} messages.")
            } else {
                message.message
            });
        }
    }
    fn empty(&self) -> bool {
        self.affected.is_none() && self.messages.is_empty()
    }
}

struct Producer<'a> {
    db: &'a mut Db,
    results: Arc<ResultSpool>,
    max_schema_bytes: usize,
    pending: Pending,
    sets: usize,
}

impl Producer<'_> {
    fn begin(&mut self, columns: Vec<choscordb_driver_api::Column>) -> Result<usize> {
        self.sets += 1;
        if self.sets > MAX_RESULT_SETS {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                format!("The script returned more than {MAX_RESULT_SETS} results"),
            ));
        }
        self.results.begin_set(columns)
    }

    fn end(&mut self, set: usize, more: bool) -> Result<()> {
        let pending = std::mem::take(&mut self.pending);
        {
            let mut state = self.results.lock()?;
            let set = &mut state.sets[set];
            set.done = true;
            set.finalized = true;
            set.summary.affected_rows = pending.affected;
            set.summary.warnings = pending.messages;
            set.summary.has_more_results = more;
            set.summary.transaction_active = Some(self.db.in_transaction());
        }
        self.results.notify();
        Ok(())
    }

    fn flush_counts(&mut self, more: bool) -> Result<()> {
        let set = self.begin(Vec::new())?;
        self.end(set, more)
    }

    async fn rows(&mut self, set: usize, kinds: Arc<[Kind]>) -> Result<()> {
        let mut batch_rows = 1;
        let mut ended = false;
        while !ended {
            let mut batch = Vec::with_capacity(batch_rows);
            let mut bytes = 0usize;
            while batch.len() < batch_rows && bytes < SPOOL_BATCH_BYTES {
                let Some(row) = self.db.next_row().await? else {
                    ended = true;
                    break;
                };
                bytes = bytes.saturating_add(wire_bytes(&row));
                batch.push(row);
            }
            if batch.is_empty() {
                break;
            }
            let written = batch.len() as u64;
            let kinds = kinds.clone();
            self.results
                .append(set, written, move |writer| {
                    batch.into_iter().try_for_each(|row| {
                        writer.write(
                            row.into_iter()
                                .zip(kinds.iter())
                                .map(|(value, kind)| cell(*kind, value))
                                .collect(),
                        )
                    })
                })
                .await?;
            batch_rows = (batch_rows * 2).min(SPOOL_BATCH_ROWS);
        }
        Ok(())
    }

    async fn batch(&mut self, sql: &str, more_batches: bool) -> Result<()> {
        let mut result = self.db.batch(sql.to_owned()).await?;
        loop {
            self.pending.gather(self.db);
            match result {
                StatementResult::End => return Ok(()),
                StatementResult::NoRows { rows_affected } => {
                    if let Some(rows) = rows_affected {
                        let total = self.pending.affected.unwrap_or(0).saturating_add(rows);
                        self.pending.affected = Some(total);
                    }
                    result = self.db.advance().await?;
                }
                StatementResult::Rows => {
                    if self.pending.affected.is_some() {
                        self.flush_counts(true)?;
                    }
                    let metadata = self.db.client.get_metadata();
                    let schema = columns(metadata, self.max_schema_bytes)?;
                    let kinds = metadata.iter().map(kind).collect();
                    let set = self.begin(schema)?;
                    self.rows(set, kinds).await?;
                    let next = self.db.advance().await;
                    self.pending.gather(self.db);
                    let more = more_batches || !matches!(next, Ok(StatementResult::End));
                    self.end(set, more)?;
                    result = next?;
                }
            }
        }
    }
}

pub(crate) async fn produce(db: &mut Db, request: Request) -> Result<()> {
    let batches = tsql_batches(&request.sql).map_err(|message| invalid(&message))?;
    if !request.auto_commit && !db.in_transaction() {
        db.run("BEGIN TRANSACTION").await?;
    }
    let mut producer = Producer {
        db,
        results: request.results,
        max_schema_bytes: request.max_schema_bytes,
        pending: Pending::default(),
        sets: 0,
    };
    let last = batches.len().saturating_sub(1);
    for (index, batch) in batches.into_iter().enumerate() {
        for repeat in 1..=batch.repeats {
            let more = index < last || repeat < batch.repeats;
            producer
                .batch(&request.sql[batch.range.clone()], more)
                .await?;
        }
    }
    if producer.sets == 0 || !producer.pending.empty() {
        producer.flush_counts(false)?;
    } else if let Some(set) = producer.results.lock()?.sets.last_mut() {
        set.summary.has_more_results = false;
        set.summary.transaction_active = Some(producer.db.in_transaction());
    }
    Ok(())
}
