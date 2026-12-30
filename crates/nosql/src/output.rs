use crate::error::schema_limit;
use choscordb_driver_api::{
    Column, DriverError, ErrorKind, Result, ResultSpool, Row, SPOOL_BATCH_BYTES, SPOOL_BATCH_ROWS,
    SpooledSet, row_estimated_bytes,
};
use std::sync::Arc;

pub struct Output {
    results: Arc<ResultSpool>,
    max_schema_bytes: usize,
    set: Option<usize>,
    more: bool,
}

pub(crate) fn schema_bytes(columns: &[Column]) -> usize {
    columns
        .iter()
        .map(|column| {
            std::mem::size_of::<Column>() + column.name.len() + column.database_type.len()
        })
        .sum()
}

impl Output {
    pub(crate) fn new(results: Arc<ResultSpool>, max_schema_bytes: usize) -> Self {
        Self {
            results,
            max_schema_bytes,
            set: None,
            more: false,
        }
    }

    pub(crate) fn next_statement(&mut self, more: bool) {
        self.set = None;
        self.more = more;
    }

    pub fn begin(&mut self, columns: Vec<Column>) -> Result<()> {
        if schema_bytes(&columns) > self.max_schema_bytes {
            return Err(schema_limit());
        }
        self.set = Some(self.results.begin_set(columns)?);
        Ok(())
    }

    fn open_set(&mut self) -> Result<usize> {
        match self.set {
            Some(set) => Ok(set),
            None => {
                self.begin(Vec::new())?;
                self.set.ok_or_else(missing_set)
            }
        }
    }

    pub async fn rows(&mut self, rows: Vec<Row>) -> Result<()> {
        let set = self.open_set()?;
        let mut batch = Vec::new();
        let mut bytes = 0;
        for row in rows {
            bytes += row_estimated_bytes(&row);
            batch.push(row);
            if batch.len() >= SPOOL_BATCH_ROWS || bytes >= SPOOL_BATCH_BYTES {
                self.append(set, std::mem::take(&mut batch)).await?;
                bytes = 0;
            }
        }
        self.append(set, batch).await
    }

    async fn append(&self, set: usize, rows: Vec<Row>) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        self.results
            .append(set, rows.len() as u64, move |writer| {
                rows.into_iter().try_for_each(|row| writer.write(row))
            })
            .await
    }

    pub async fn table(&mut self, columns: Vec<Column>, rows: Vec<Row>) -> Result<()> {
        self.begin(columns)?;
        self.rows(rows).await
    }

    fn summarize(&mut self, change: impl FnOnce(&mut SpooledSet)) -> Result<()> {
        let index = self.open_set()?;
        change(
            self.results
                .lock()?
                .sets
                .get_mut(index)
                .ok_or_else(missing_set)?,
        );
        Ok(())
    }

    pub fn affected(&mut self, rows: u64) -> Result<()> {
        self.summarize(|set| set.summary.affected_rows = Some(rows))
    }

    pub fn warn(&mut self, warning: impl Into<String>) -> Result<()> {
        self.summarize(|set| set.summary.warnings.push(warning.into()))
    }

    pub(crate) fn finish(&mut self) -> Result<()> {
        let more = self.more;
        self.summarize(|set| {
            set.done = true;
            set.finalized = true;
            set.summary.has_more_results = more;
            set.summary.transaction_active = Some(false);
        })?;
        self.results.notify();
        Ok(())
    }
}

fn missing_set() -> DriverError {
    DriverError::new(ErrorKind::Internal, "The result set is missing.")
}
