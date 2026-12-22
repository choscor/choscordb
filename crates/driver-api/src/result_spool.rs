use crate::{
    CancelHandle, Cancellation, Column, DeferredReader, DriverError, ErrorKind, PageSize,
    QuerySummary, Result, ResultCursor, ResultPage, Row, Value, ValueSpool, row_codec,
    row_estimated_bytes,
};
use async_trait::async_trait;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    sync::{Arc, Mutex, MutexGuard},
};

pub const SPOOL_BATCH_ROWS: usize = 256;
pub const SPOOL_BATCH_BYTES: usize = 4 * 1024 * 1024;
const MAX_INLINE_VALUE_BYTES: usize = 16 * 1024;
const MAX_INLINE_ROW_BYTES: usize = 64 * 1024;
const MAX_ENCODED_ROW_BYTES: usize = 4 * 1024 * 1024;

pub struct SpooledSet {
    file: Arc<Mutex<File>>,
    count: u64,
    pub columns: Vec<Column>,
    pub done: bool,
    pub finalized: bool,
    pub summary: QuerySummary,
}

#[derive(Default)]
pub struct SpoolState {
    pub sets: Vec<SpooledSet>,
    pub done: bool,
    pub failure: Option<(usize, DriverError)>,
}

impl SpoolState {
    pub fn interrupt(&mut self, error: DriverError) {
        self.failure = Some((self.sets.len().saturating_sub(1), error));
    }
    pub fn finish(&mut self, failure: Option<DriverError>) {
        self.done = true;
        self.failure = failure.map(|failure| {
            let set = if matches!(failure.kind, ErrorKind::Cancelled | ErrorKind::Timeout) {
                self.sets.len().saturating_sub(1)
            } else {
                self.sets
                    .last()
                    .map_or(0, |set| self.sets.len() - usize::from(!set.done))
            };
            (set, failure)
        });
        if let Some((set, _)) = &self.failure
            && *set > 0
        {
            self.sets[*set - 1].summary.has_more_results = true;
        }
    }
}

pub struct ResultSpool {
    state: Mutex<SpoolState>,
    changed: tokio::sync::Notify,
    values: ValueSpool,
    cancelled: DriverError,
}

fn failed(_: std::io::Error) -> DriverError {
    DriverError::new(ErrorKind::Internal, "Result storage failed")
}

fn lock_failed() -> DriverError {
    DriverError::new(ErrorKind::Internal, "Result storage lock failed")
}

fn worker_failed() -> DriverError {
    DriverError::new(ErrorKind::Internal, "Result storage worker failed")
}

fn limit() -> DriverError {
    DriverError::new(ErrorKind::ResourceLimit, "Result exceeds the memory budget")
}

pub struct RowWriter<'a> {
    file: &'a Mutex<File>,
    values: ValueSpool,
}

impl RowWriter<'_> {
    pub fn write(&mut self, mut row: Row) -> Result<()> {
        let mut inline = 0usize;
        for value in &mut row {
            let too_large = |bytes: usize| {
                bytes > MAX_INLINE_VALUE_BYTES
                    || inline.saturating_add(bytes) > MAX_INLINE_ROW_BYTES
            };
            let deferred = match value {
                Value::Text(text) | Value::Json(text) if too_large(text.len()) => {
                    Some(self.values.store(text.as_bytes(), true)?)
                }
                Value::Binary(bytes) if too_large(bytes.len()) => {
                    Some(self.values.store(bytes, false)?)
                }
                _ => None,
            };
            if let Some(deferred) = deferred {
                *value = deferred;
            }
            inline = inline.saturating_add(value.estimated_bytes());
        }
        let bytes = row_codec::encode(&row)?;
        if bytes.len() > MAX_ENCODED_ROW_BYTES {
            return Err(limit());
        }
        let bound = bytes
            .len()
            .saturating_mul(2)
            .saturating_add(row.len() * std::mem::size_of::<Value>())
            .saturating_add(std::mem::size_of::<Row>());
        let mut file = self.file.lock().map_err(|_| lock_failed())?;
        file.seek(SeekFrom::End(0)).map_err(failed)?;
        file.write_all(&(bound as u64).to_le_bytes())
            .map_err(failed)?;
        file.write_all(&(bytes.len() as u64).to_le_bytes())
            .map_err(failed)?;
        file.write_all(&bytes).map_err(failed)
    }
}

impl ResultSpool {
    pub fn new(values: ValueSpool, cancelled: DriverError) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(SpoolState::default()),
            changed: tokio::sync::Notify::new(),
            values,
            cancelled,
        })
    }
    pub fn lock(&self) -> Result<MutexGuard<'_, SpoolState>> {
        self.state.lock().map_err(|_| lock_failed())
    }
    pub fn notify(&self) {
        self.changed.notify_waiters();
    }
    pub fn begin_set(&self, columns: Vec<Column>) -> Result<usize> {
        let file = Arc::new(Mutex::new(tempfile::tempfile().map_err(failed)?));
        let index = {
            let mut state = self.lock()?;
            state.sets.push(SpooledSet {
                file,
                count: 0,
                columns,
                done: false,
                finalized: false,
                summary: QuerySummary::default(),
            });
            state.sets.len() - 1
        };
        self.notify();
        Ok(index)
    }
    pub async fn append(
        &self,
        set: usize,
        rows: u64,
        write: impl FnOnce(&mut RowWriter<'_>) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let file = self.lock()?.sets[set].file.clone();
        let values = self.values.clone();
        tokio::task::spawn_blocking(move || {
            write(&mut RowWriter {
                file: &file,
                values,
            })
        })
        .await
        .map_err(|_| worker_failed())??;
        self.lock()?.sets[set].count += rows;
        self.notify();
        Ok(())
    }
    pub async fn open(
        self: &Arc<Self>,
        cancel: Arc<Cancellation>,
        independent: bool,
    ) -> Result<SpooledCursor> {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let ready = {
                let state = self.lock()?;
                if let Some((0, failure)) = &state.failure {
                    return Err(failure.clone());
                }
                state
                    .sets
                    .first()
                    .filter(|set| !set.columns.is_empty() || set.finalized || state.done)
                    .map(|set| set.columns.clone())
            };
            if let Some(columns) = ready {
                return Ok(SpooledCursor {
                    shared: self.clone(),
                    columns,
                    set: 0,
                    position: 0,
                    offset: 0,
                    page: 0,
                    cancel,
                    independent,
                    closed: false,
                });
            }
            changed.await;
        }
    }
}

pub struct SpooledCursor {
    shared: Arc<ResultSpool>,
    columns: Vec<Column>,
    set: usize,
    position: u64,
    offset: u64,
    page: u64,
    cancel: Arc<Cancellation>,
    independent: bool,
    closed: bool,
}

impl SpooledCursor {
    fn check_interruption(&self, state: &SpoolState, set: usize) -> Result<()> {
        if let Some((index, failure)) = &state.failure
            && (set >= *index || matches!(failure.kind, ErrorKind::Cancelled | ErrorKind::Timeout))
        {
            return Err(failure.clone());
        }
        if !state.done && self.cancel.is_cancelled() {
            return Err(self.shared.cancelled.clone());
        }
        Ok(())
    }
}

fn read_page(
    file: &mut File,
    mut position: u64,
    count: u64,
    index: u64,
    columns: usize,
    size: PageSize,
    max: usize,
) -> Result<(ResultPage, u64, u64)> {
    let mut page = ResultPage {
        index,
        rows: Vec::with_capacity(size.get() as usize),
        has_more: false,
    };
    if max < std::mem::size_of::<ResultPage>() {
        return Err(limit());
    }
    let mut used = std::mem::size_of::<ResultPage>();
    while position < count && page.rows.len() < size.get() as usize {
        let offset = file.stream_position().map_err(failed)?;
        let mut bound = [0; 8];
        file.read_exact(&mut bound).map_err(failed)?;
        let bound = u64::from_le_bytes(bound);
        if bound > max.saturating_sub(used) as u64 {
            file.seek(SeekFrom::Start(offset)).map_err(failed)?;
            if page.rows.is_empty() {
                return Err(limit());
            }
            break;
        }
        let mut len = [0; 8];
        file.read_exact(&mut len).map_err(failed)?;
        let len = u64::from_le_bytes(len);
        if len > bound {
            return Err(limit());
        }
        let mut bytes = vec![0; len as usize];
        file.read_exact(&mut bytes).map_err(failed)?;
        let row = row_codec::decode(&bytes, columns)?;
        used += std::mem::size_of::<Row>() + row_estimated_bytes(&row);
        page.rows.push(row);
        position += 1;
    }
    page.rows.shrink_to_fit();
    page.has_more = position < count;
    Ok((page, position, file.stream_position().map_err(failed)?))
}

#[async_trait]
impl ResultCursor for SpooledCursor {
    fn independent_cancellation_handle(&self) -> Option<Arc<dyn CancelHandle>> {
        Some(self.cancel.clone())
    }
    fn deferred_reader(&self) -> Option<Arc<dyn DeferredReader>> {
        Some(self.shared.values.reader())
    }
    fn columns(&self) -> &[Column] {
        &self.columns
    }
    async fn fetch_page_bounded(&mut self, size: PageSize, max: usize) -> Result<ResultPage> {
        if self.closed {
            return Err(DriverError::new(
                ErrorKind::Disconnected,
                "The result is closed",
            ));
        }
        loop {
            let changed = self.shared.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let available = {
                let state = self.shared.lock()?;
                self.check_interruption(&state, self.set)?;
                let set = &state.sets[self.set];
                (set.count > self.position.saturating_add(u64::from(size.get()))
                    || set.done && (set.finalized || state.done || self.set + 1 < state.sets.len()))
                .then(|| (set.file.clone(), set.count, set.done, set.columns.len()))
            };
            if let Some((file, count, done, columns)) = available {
                let position = self.position;
                let offset = self.offset;
                let index = self.page;
                let (mut page, position, offset) = tokio::task::spawn_blocking(move || {
                    let mut file = file.lock().map_err(|_| lock_failed())?;
                    file.seek(SeekFrom::Start(offset)).map_err(failed)?;
                    read_page(&mut file, position, count, index, columns, size, max)
                })
                .await
                .map_err(|_| worker_failed())??;
                {
                    let state = self.shared.lock()?;
                    self.check_interruption(&state, self.set)?;
                }
                page.has_more |= !done;
                self.position = position;
                self.offset = offset;
                self.page += 1;
                return Ok(page);
            }
            changed.await;
        }
    }
    async fn next_result_set(&mut self) -> Result<bool> {
        loop {
            let changed = self.shared.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let state = self.shared.lock()?;
                self.check_interruption(&state, self.set + 1)?;
                if let Some(next) = state.sets.get(self.set + 1) {
                    self.set += 1;
                    self.columns = next.columns.clone();
                    self.position = 0;
                    self.offset = 0;
                    self.page = 0;
                    return Ok(true);
                }
                if state.done {
                    return Ok(false);
                }
            }
            changed.await;
        }
    }
    fn summary(&self) -> QuerySummary {
        self.shared
            .lock()
            .map(|state| {
                let mut summary = state.sets[self.set].summary.clone();
                if self.independent {
                    summary.transaction_active = None;
                    summary.sql_mode = None;
                }
                summary
            })
            .unwrap_or_default()
    }
    async fn close(&mut self) -> Result<()> {
        self.closed = true;
        if !self.shared.lock()?.done {
            self.cancel.request();
        }
        Ok(())
    }
}

impl Drop for SpooledCursor {
    fn drop(&mut self) {
        if self.shared.lock().is_ok_and(|state| !state.done) {
            self.cancel.request();
        }
    }
}
