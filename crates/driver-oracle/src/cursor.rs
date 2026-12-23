use crate::conversion::Described;
use crate::error::{closed, from_oracle};
use crate::session::{Guard, blocking, call, interrupted};
use crate::value::{Kind, cell, column, kind};
use async_trait::async_trait;
use choscordb_driver_api::{
    CancelHandle, CancelSignal, Column, DriverError, ErrorKind, PageSize, QuerySummary, Result,
    ResultCursor, ResultPage, Row, row_estimated_bytes,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::time::Instant;

pub(crate) type Rows = Box<dyn Iterator<Item = oracle::Result<oracle::Row>> + Send>;

pub(crate) struct Shape {
    pub(crate) columns: Vec<Column>,
    kinds: Vec<Kind>,
}

impl Shape {
    pub(crate) fn of(info: &[oracle::ColumnInfo]) -> Self {
        Self {
            columns: info.iter().map(column).collect(),
            kinds: info.iter().map(|info| kind(info.oracle_type())).collect(),
        }
    }
    pub(crate) fn converted(info: &[oracle::ColumnInfo], described: Vec<Described>) -> Self {
        let mut shape = Self::of(info);
        for ((column, kind), described) in shape
            .columns
            .iter_mut()
            .zip(&mut shape.kinds)
            .zip(described)
        {
            column.name = described.name;
            if let Some(conversion) = described.conversion {
                column.database_type = conversion.database_type.into();
                *kind = conversion.kind;
            }
        }
        shape
    }
    pub(crate) fn empty() -> Self {
        Self {
            columns: Vec::new(),
            kinds: Vec::new(),
        }
    }
    pub(crate) fn estimated_bytes(&self) -> usize {
        std::mem::size_of::<Vec<Column>>()
            + self
                .columns
                .iter()
                .map(|column| {
                    std::mem::size_of::<Column>() + column.name.len() + column.database_type.len()
                })
                .sum::<usize>()
    }
    fn row(&self, row: &oracle::Row) -> Row {
        row.sql_values()
            .iter()
            .zip(self.kinds.iter().zip(&self.columns))
            .map(|(value, (kind, column))| cell(kind, &column.database_type, value))
            .collect()
    }
}

pub(crate) struct Settings {
    pub(crate) cancel: Arc<CancelSignal>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) commit_at_end: bool,
    pub(crate) closed: Arc<AtomicBool>,
}

pub(crate) struct OracleCursor {
    conn: Arc<oracle::Connection>,
    rows: Option<Rows>,
    shape: Arc<Shape>,
    pending: Option<Row>,
    index: u64,
    summary: QuerySummary,
    settings: Settings,
}

struct Batch {
    rows: Vec<Row>,
    overflow: Option<Row>,
    exhausted: bool,
    failure: Option<oracle::Error>,
}

fn page_base() -> usize {
    std::mem::size_of::<ResultPage>()
}

fn read_batch(
    result: &mut Rows,
    shape: &Shape,
    pending: Option<Row>,
    size: usize,
    max: usize,
) -> Batch {
    let mut batch = Batch {
        rows: Vec::new(),
        overflow: None,
        exhausted: false,
        failure: None,
    };
    let mut bytes = page_base();
    let mut admit = |row: Row, batch: &mut Batch| {
        let cost = std::mem::size_of::<Row>() + row_estimated_bytes(&row);
        if bytes + cost > max {
            batch.overflow = Some(row);
            false
        } else {
            bytes += cost;
            batch.rows.push(row);
            true
        }
    };
    if let Some(row) = pending
        && !admit(row, &mut batch)
    {
        return batch;
    }
    while batch.rows.len() < size {
        match result.next() {
            None => {
                batch.exhausted = true;
                break;
            }
            Some(Err(error)) => {
                batch.failure = Some(error);
                break;
            }
            Some(Ok(row)) => {
                if !admit(shape.row(&row), &mut batch) {
                    break;
                }
            }
        }
    }
    batch.rows.shrink_to_fit();
    batch
}

impl OracleCursor {
    pub(crate) fn new(
        conn: Arc<oracle::Connection>,
        rows: Option<Rows>,
        shape: Shape,
        summary: QuerySummary,
        settings: Settings,
    ) -> Self {
        Self {
            conn,
            rows,
            shape: Arc::new(shape),
            pending: None,
            index: 0,
            summary,
            settings,
        }
    }
    fn guard(&self) -> Guard<'_> {
        Guard {
            cancel: Some(&self.settings.cancel),
            deadline: self.settings.deadline,
        }
    }
    async fn finish(&mut self) -> Result<()> {
        let rows = self.rows.take();
        self.pending = None;
        if self.settings.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        let commit = std::mem::take(&mut self.settings.commit_at_end);
        if rows.is_none() && !commit {
            return Ok(());
        }
        call(&self.conn, Guard::NONE, move |conn| {
            drop(rows);
            if commit { conn.commit() } else { Ok(()) }
        })
        .await
    }
}

#[async_trait]
impl ResultCursor for OracleCursor {
    fn independent_cancellation_handle(&self) -> Option<Arc<dyn CancelHandle>> {
        Some(self.settings.cancel.clone())
    }
    fn columns(&self) -> &[Column] {
        &self.shape.columns
    }
    async fn fetch_page_bounded(&mut self, size: PageSize, max: usize) -> Result<ResultPage> {
        if max < page_base() {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Oracle result page exceeds the memory budget",
            ));
        }
        if self.settings.closed.load(Ordering::Acquire) {
            return Err(closed());
        }
        let Some(mut result) = self.rows.take() else {
            let index = self.index;
            self.index += 1;
            return Ok(ResultPage {
                index,
                rows: Vec::new(),
                has_more: false,
            });
        };
        let shape = self.shape.clone();
        let pending = self.pending.take();
        let size = size.get() as usize;
        let (outcome, interrupt) = blocking(&self.conn, self.guard(), move |_| {
            let batch = read_batch(&mut result, &shape, pending, size, max);
            (result, batch)
        })
        .await?;
        let (result, batch) = outcome;
        self.rows = Some(result);
        if let Some(error) = batch.failure {
            self.rows = None;
            return Err(match interrupt {
                Some(interrupt) if crate::error::is_cancel(&error) => interrupted(interrupt),
                _ => from_oracle(error),
            });
        }
        if batch.rows.is_empty()
            && let Some(row) = batch.overflow
        {
            self.pending = Some(row);
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "An Oracle row exceeds the result memory budget",
            ));
        }
        let has_more = !batch.exhausted || batch.overflow.is_some();
        self.pending = batch.overflow;
        if !has_more {
            self.finish().await?;
        }
        let index = self.index;
        self.index += 1;
        Ok(ResultPage {
            index,
            rows: batch.rows,
            has_more,
        })
    }
    fn summary(&self) -> QuerySummary {
        self.summary.clone()
    }
    async fn close(&mut self) -> Result<()> {
        self.finish().await
    }
}
