use crate::data_file::Access;
use crate::error::{closed, from_engine, invalid, over_budget};
use crate::ffi::{Answer, Chunk, ColumnShape, Outcome, Prepared};
use crate::session::{Db, Session, StreamSlot, lock};
use crate::value::{column, row, schema_bytes};
use async_trait::async_trait;
use choscordb_driver_api::{
    CallGuard, CancelHandle, CancelSignal, Column, DeferredReader, DriverError, ErrorKind, Handle,
    PageSize, QuerySummary, Result, ResultCursor, ResultPage, Row, Value, ValueSpool,
    row_estimated_bytes,
};
use choscordb_sql_language::{SqlDialect, explained_statement, leading_word};
use std::sync::Arc;
use tokio::time::Instant;

const SELECT_STATEMENT: u32 = 1;
const EXPLAIN_STATEMENT: u32 = 4;
const TRANSACTION_STATEMENT: u32 = 10;
const READING_STATEMENTS: [u32; 3] = [SELECT_STATEMENT, EXPLAIN_STATEMENT, 20];

pub(crate) struct Stream {
    answer: Answer,
    chunk: Option<(Chunk, usize)>,
    pending: Option<Row>,
}

impl Stream {
    pub(crate) fn new(answer: Answer) -> Self {
        Self {
            answer,
            chunk: None,
            pending: None,
        }
    }

    fn next_row(&mut self, values: &mut ValueSpool) -> Result<Option<Row>> {
        if let Some(row) = self.pending.take() {
            return Ok(Some(row));
        }
        loop {
            if let Some((chunk, position)) = &mut self.chunk
                && *position < chunk.rows()
            {
                let mut cells = row(chunk, *position);
                *position += 1;
                values.defer_large(&mut cells)?;
                return Ok(Some(cells));
            }
            self.chunk = None;
            match self.answer.next_chunk().map_err(from_engine)? {
                Some(chunk) => self.chunk = Some((chunk, 0)),
                None => return Ok(None),
            }
        }
    }

    pub(crate) fn page(
        &mut self,
        values: &mut ValueSpool,
        index: u64,
        size: PageSize,
        max_bytes: usize,
    ) -> Result<ResultPage> {
        let mut page = ResultPage {
            index,
            rows: Vec::new(),
            has_more: false,
        };
        let mut used = size_of::<ResultPage>();
        while let Some(row) = self.next_row(values)? {
            let bytes = size_of::<Row>() + row_estimated_bytes(&row);
            if page.rows.len() == size.get() as usize || used.saturating_add(bytes) > max_bytes {
                self.pending = Some(row);
                if page.rows.is_empty() {
                    return Err(over_budget());
                }
                page.has_more = true;
                break;
            }
            used += bytes;
            page.rows.push(row);
        }
        page.rows.shrink_to_fit();
        Ok(page)
    }
}

pub(crate) struct Request {
    pub(crate) sql: String,
    pub(crate) access: Access,
    pub(crate) auto_commit: bool,
    pub(crate) max_schema_bytes: usize,
    pub(crate) cancel: Arc<CancelSignal>,
    pub(crate) deadline: Option<Instant>,
}

struct Started {
    stream: Option<StreamSlot>,
    columns: Vec<Column>,
    summary: QuerySummary,
}

pub(crate) fn checked_columns(shapes: &[ColumnShape], max_bytes: usize) -> Result<Vec<Column>> {
    let columns: Vec<Column> = shapes.iter().map(column).collect();
    if schema_bytes(&columns) > max_bytes {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "Result schema exceeds memory budget",
        ));
    }
    Ok(columns)
}

fn only_statement(db: &Db, sql: &str) -> Result<Prepared> {
    let script = db.link().script(sql).map_err(from_engine)?;
    match script.len() {
        0 => Err(invalid("Enter a DuckDB statement to run")),
        1 => script.prepare(0).map_err(from_engine),
        _ => Err(DriverError::new(
            ErrorKind::Unsupported,
            "Run one DuckDB statement at a time",
        )),
    }
}

fn transaction(db: &mut Db, sql: &str, statement: Prepared) -> Result<Started> {
    let ends = |words: [&str; 2]| {
        leading_word(sql, SqlDialect::Standard).is_some_and(|word| words.contains(&word.as_str()))
    };
    if db.in_transaction() && ends(["COMMIT", "END"]) {
        db.end(true)?;
    } else if db.in_transaction() && ends(["ROLLBACK", "ABORT"]) {
        db.end(false)?;
    } else {
        db.execute(statement, false)?;
        db.opened(true);
    }
    Ok(Started {
        stream: None,
        columns: Vec::new(),
        summary: QuerySummary {
            transaction_active: Some(db.in_transaction()),
            ..Default::default()
        },
    })
}

fn explains_a_read(db: &Db, sql: &str) -> bool {
    explained_statement(sql, SqlDialect::Duckdb)
        .and_then(|explained| only_statement(db, explained).ok())
        .is_some_and(|explained| READING_STATEMENTS.contains(&explained.statement_type()))
}

fn started(db: &mut Db, request: &Request) -> Result<Started> {
    db.stop_stream();
    let statement = only_statement(db, &request.sql)?;
    if statement.parameters() > 0 {
        return Err(invalid(
            "The statement has parameters without values. Replace each parameter with a value.",
        ));
    }
    let statement_type = statement.statement_type();
    if statement_type == TRANSACTION_STATEMENT {
        return transaction(db, &request.sql, statement);
    }
    if !READING_STATEMENTS.contains(&statement_type)
        || (statement_type == EXPLAIN_STATEMENT && !explains_a_read(db, &request.sql))
    {
        request.access.require_write()?;
    }
    checked_columns(&statement.columns(), request.max_schema_bytes)?;
    let mut answer = db.execute(statement, statement_type == SELECT_STATEMENT)?;
    if !READING_STATEMENTS.contains(&statement_type) {
        db.wrote();
    }
    let affected_rows = match answer.outcome() {
        Outcome::Rows => {
            return Ok(Started {
                columns: checked_columns(answer.columns(), request.max_schema_bytes)?,
                stream: Some(db.start_stream(Stream::new(answer))),
                summary: QuerySummary {
                    transaction_active: Some(db.in_transaction()),
                    ..Default::default()
                },
            });
        }
        Outcome::ChangedRows(rows) => Some(rows),
        Outcome::Nothing => None,
    };
    Ok(Started {
        stream: None,
        columns: Vec::new(),
        summary: QuerySummary {
            affected_rows,
            transaction_active: Some(db.in_transaction()),
            ..Default::default()
        },
    })
}

fn start(db: &mut Db, request: &Request) -> Result<Started> {
    if request.auto_commit || db.in_transaction() {
        return started(db, request);
    }
    db.begin(true)?;
    let result = started(db, request);
    if result.is_err() {
        db.end(false)?;
    }
    result
}

pub(crate) async fn run(session: Arc<Session>, request: Request) -> Result<DuckDbCursor> {
    let source_sql_bytes = request.sql.len();
    let (cancel, deadline) = (request.cancel.clone(), request.deadline);
    let started = session
        .call(
            CallGuard {
                cancel: Some(&cancel),
                deadline,
            },
            move |db| start(db, &request),
        )
        .await?;
    Ok(DuckDbCursor {
        session,
        stream: started.stream,
        columns: started.columns,
        summary: started.summary,
        values: ValueSpool::new()?,
        source_sql_bytes,
        cancel,
        deadline,
        index: 0,
        failed: false,
    })
}

pub(crate) struct DuckDbCursor {
    session: Arc<Session>,
    stream: Option<StreamSlot>,
    columns: Vec<Column>,
    summary: QuerySummary,
    values: ValueSpool,
    source_sql_bytes: usize,
    cancel: Arc<CancelSignal>,
    deadline: Option<Instant>,
    index: u64,
    failed: bool,
}

fn resumable(error: &DriverError) -> bool {
    error.kind == ErrorKind::ResourceLimit && error.vendor_code.is_none()
}

fn superseded() -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        "A later statement closed this result. Run the query again to see more rows.",
    )
}

#[async_trait]
impl ResultCursor for DuckDbCursor {
    fn independent_cancellation_handle(&self) -> Option<Arc<dyn CancelHandle>> {
        Some(self.cancel.clone())
    }
    fn deferred_reader(&self) -> Option<Arc<dyn DeferredReader>> {
        Some(self.values.reader())
    }
    fn columns(&self) -> &[Column] {
        &self.columns
    }
    async fn fetch_page_bounded(&mut self, size: PageSize, max_bytes: usize) -> Result<ResultPage> {
        if max_bytes < size_of::<ResultPage>() {
            return Err(over_budget());
        }
        if self.failed {
            return Err(superseded());
        }
        let index = self.index;
        let Some(slot) = self.stream.clone() else {
            self.index += 1;
            return Ok(ResultPage {
                index,
                rows: Vec::new(),
                has_more: false,
            });
        };
        let mut values = self.values.clone();
        let result = self
            .session
            .call(
                CallGuard {
                    cancel: Some(&self.cancel),
                    deadline: self.deadline,
                },
                move |db| {
                    let page = lock(&slot).as_mut().ok_or_else(superseded)?.page(
                        &mut values,
                        index,
                        size,
                        max_bytes,
                    );
                    let finished = match &page {
                        Ok(page) => !page.has_more,
                        Err(error) => !resumable(error),
                    };
                    if finished {
                        db.finish_stream(&slot);
                    }
                    page.map(|page| (page, db.in_transaction()))
                },
            )
            .await;
        match result {
            Ok((page, transaction_active)) => {
                if !page.has_more {
                    self.stream = None;
                }
                self.summary.transaction_active = Some(transaction_active);
                self.index += 1;
                Ok(page)
            }
            Err(error) => {
                if !resumable(&error) {
                    self.stream = None;
                    self.failed = true;
                }
                Err(error)
            }
        }
    }
    async fn load_value(&mut self, handle: Handle) -> Result<Value> {
        self.values.load(handle)
    }
    fn retained_bytes_after_completion(&self) -> Option<usize> {
        Some(64 * 1024 + self.source_sql_bytes + size_of::<Self>() + schema_bytes(&self.columns))
    }
    fn summary(&self) -> QuerySummary {
        self.summary.clone()
    }
    async fn close(&mut self) -> Result<()> {
        let Some(slot) = self.stream.take() else {
            return Ok(());
        };
        let result = self
            .session
            .call(CallGuard::NONE, move |db| {
                db.finish_stream(&slot);
                Ok(())
            })
            .await;
        match result {
            Err(error) if error.message == closed().message => Ok(()),
            result => result,
        }
    }
}
