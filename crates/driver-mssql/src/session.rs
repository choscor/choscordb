use crate::error::{cancelled, closed, from_tds, timed_out, worker_failed};
use crate::value::text;
use choscordb_driver_api::{
    CancelSignal, DriverError, ErrorKind, MAX_CATALOG_OBJECTS, Result, ResultSpool, catalog_limit,
    contain_fault,
};
use futures_util::future::BoxFuture;
use mssql_tds::{
    connection::tds_client::{ExecuteOptions, ResultSet, StatementResult, TdsClient},
    core::CancelHandle as TdsCancel,
    datatypes::{column_values::ColumnValues, sql_string::SqlString, sqltypes::SqlType},
    message::parameters::rpc_parameters::{RpcParameter, StatusFlags},
};
use std::sync::{Arc, Mutex};
use tokio::{
    sync::oneshot,
    task::JoinHandle,
    time::{Duration, Instant},
};

const CANCEL_TIMEOUT_SECONDS: u32 = 5;
const MAX_INLINE_TEXT_UNITS: usize = 4_000;

pub(crate) struct Db {
    pub(crate) client: TdsClient,
    stop: TdsCancel,
}

fn stoppable() -> TdsCancel {
    let mut stop = TdsCancel::new();
    stop.set_cancel_timeout_secs(CANCEL_TIMEOUT_SECONDS);
    stop
}

pub(crate) fn text_parameter(value: Option<&str>) -> SqlType {
    let string = |value: &str| {
        SqlString::new(
            value.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            mssql_tds::datatypes::sql_string::EncodingType::Utf16,
        )
    };
    match value {
        Some(value) if value.encode_utf16().count() > MAX_INLINE_TEXT_UNITS => {
            SqlType::NVarcharMax(Some(string(value)))
        }
        value => SqlType::NVarchar(value.map(string), 4_000),
    }
}

pub(crate) fn parameters(values: Vec<SqlType>) -> Vec<RpcParameter> {
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            RpcParameter::new(Some(format!("@P{}", index + 1)), StatusFlags::NONE, value)
        })
        .collect()
}

pub(crate) type Texts = Vec<Option<String>>;

impl Db {
    pub(crate) fn new(client: TdsClient) -> Self {
        Self {
            client,
            stop: TdsCancel::new(),
        }
    }

    pub(crate) fn rearm(&mut self) {
        self.stop = stoppable().child_handle();
    }

    pub(crate) async fn batch(&mut self, sql: String) -> Result<StatementResult> {
        self.client
            .execute(
                sql,
                ExecuteOptions {
                    cancel: Some(&self.stop),
                    ..Default::default()
                },
            )
            .await
            .map_err(from_tds)
    }

    pub(crate) async fn bound(
        &mut self,
        sql: String,
        values: Vec<SqlType>,
    ) -> Result<StatementResult> {
        self.client
            .execute_sp_executesql(
                sql,
                parameters(values),
                ExecuteOptions {
                    cancel: Some(&self.stop),
                    ..Default::default()
                },
            )
            .await
            .map_err(from_tds)
    }

    pub(crate) async fn advance(&mut self) -> Result<StatementResult> {
        self.client.advance().await.map_err(from_tds)
    }

    pub(crate) async fn next_row(&mut self) -> Result<Option<Vec<ColumnValues>>> {
        self.client.next_row().await.map_err(from_tds)
    }

    pub(crate) async fn finish_batch(&mut self, mut result: StatementResult) -> Result<()> {
        while result != StatementResult::End {
            if result == StatementResult::Rows {
                while self.next_row().await?.is_some() {}
            }
            result = self.advance().await?;
        }
        Ok(())
    }

    pub(crate) async fn run(&mut self, sql: &str) -> Result<()> {
        let result = self.batch(sql.to_owned()).await?;
        self.finish_batch(result).await?;
        self.client.take_info_messages();
        Ok(())
    }

    pub(crate) async fn collect(
        &mut self,
        mut result: StatementResult,
    ) -> Result<Vec<Vec<ColumnValues>>> {
        let mut rows = Vec::new();
        while result != StatementResult::End {
            if result == StatementResult::Rows {
                rows.clear();
                while let Some(row) = self.next_row().await? {
                    if rows.len() > MAX_CATALOG_OBJECTS * 2 {
                        return Err(catalog_limit());
                    }
                    rows.push(row);
                }
            }
            result = self.advance().await?;
        }
        Ok(rows)
    }

    pub(crate) async fn rows(
        &mut self,
        sql: impl Into<String>,
        names: &[&str],
    ) -> Result<Vec<Texts>> {
        let values = names
            .iter()
            .map(|name| text_parameter(Some(name)))
            .collect();
        self.typed_rows(sql, values).await
    }

    pub(crate) async fn typed_rows(
        &mut self,
        sql: impl Into<String>,
        values: Vec<SqlType>,
    ) -> Result<Vec<Texts>> {
        let result = self.bound(sql.into(), values).await?;
        let rows = self.collect(result).await?;
        Ok(rows
            .into_iter()
            .map(|row| row.into_iter().map(text).collect())
            .collect())
    }

    pub(crate) async fn first(
        &mut self,
        sql: impl Into<String>,
        names: &[&str],
    ) -> Result<Option<Texts>> {
        Ok(self.rows(sql, names).await?.into_iter().next())
    }

    pub(crate) fn in_transaction(&self) -> bool {
        self.client.has_active_transaction()
    }

    async fn settle(mut self) -> Option<Self> {
        if self.client.is_connection_dead() {
            return None;
        }
        if self.client.command_is_busy()
            && self
                .client
                .abandon_query(CANCEL_TIMEOUT_SECONDS)
                .await
                .is_err()
        {
            return None;
        }
        self.client.take_info_messages();
        (!self.client.is_connection_dead()).then_some(self)
    }
}

enum Slot {
    Idle(Box<Db>),
    Busy(JoinHandle<Option<Box<Db>>>),
    Closed,
}

pub(crate) struct Session {
    slot: tokio::sync::Mutex<Slot>,
    active: Mutex<Option<Arc<CancelSignal>>>,
}

#[derive(Clone)]
pub(crate) struct Guard {
    pub(crate) cancel: Arc<CancelSignal>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) results: Option<Arc<ResultSpool>>,
}

impl Guard {
    pub(crate) fn none() -> Self {
        Self {
            cancel: CancelSignal::new(),
            deadline: None,
            results: None,
        }
    }
    pub(crate) fn within(duration: Duration) -> Self {
        Self {
            deadline: Some(Instant::now() + duration),
            ..Self::none()
        }
    }
}

async fn expired(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn supervised<T>(
    guard: &Guard,
    stop: &TdsCancel,
    job: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::pin!(job);
    let interrupt = tokio::select! {
        biased;
        () = guard.cancel.wait() => cancelled(),
        () = expired(guard.deadline) => timed_out(),
        done = &mut job => return done,
    };
    if let Some(results) = &guard.results {
        results.lock()?.interrupt(interrupt.clone());
        results.notify();
    }
    stop.cancel();
    match job.await {
        Ok(value) if guard.results.is_none() => Ok(value),
        Err(error) if error.kind == ErrorKind::Disconnected => Err(DriverError::new(
            interrupt.kind,
            format!("{}. The connection is closed.", interrupt.message),
        )),
        _ => Err(interrupt),
    }
}

pub(crate) type Job<T> = Box<dyn for<'a> FnOnce(&'a mut Db) -> BoxFuture<'a, Result<T>> + Send>;

pub(crate) struct Started<T> {
    outcome: oneshot::Receiver<Result<T>>,
}

impl<T> Started<T> {
    pub(crate) async fn finish(self) -> Result<T> {
        self.outcome.await.map_err(|_| worker_failed())?
    }
}

struct CancelOnDrop(Option<Arc<CancelSignal>>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(cancel) = &self.0 {
            cancel.request();
        }
    }
}

impl Session {
    pub(crate) fn new(client: TdsClient) -> Arc<Self> {
        Arc::new(Self {
            slot: tokio::sync::Mutex::new(Slot::Idle(Box::new(Db::new(client)))),
            active: Mutex::new(None),
        })
    }

    async fn idle(slot: &mut Slot) -> Result<Box<Db>> {
        if let Slot::Busy(worker) = slot {
            let finished = worker.await;
            *slot = Slot::Closed;
            return finished.map_err(|_| worker_failed())?.ok_or_else(closed);
        }
        match std::mem::replace(slot, Slot::Closed) {
            Slot::Idle(db) => Ok(db),
            Slot::Busy(_) | Slot::Closed => Err(closed()),
        }
    }

    pub(crate) async fn start<T: Send + 'static>(
        &self,
        guard: Guard,
        job: Job<T>,
    ) -> Result<Started<T>> {
        let mut slot = self.slot.lock().await;
        let mut db = Self::idle(&mut slot).await?;
        let (send, outcome) = oneshot::channel();
        if let Ok(mut active) = self.active.lock() {
            *active = Some(guard.cancel.clone());
        }
        let worker = tokio::spawn(async move {
            let parent = stoppable();
            db.stop = parent.child_handle();
            let result = supervised(&guard, &parent, contain_fault(job(&mut db))).await;
            if let Some(results) = &guard.results {
                if let Ok(mut state) = results.lock() {
                    state.finish(result.as_ref().err().cloned());
                }
                results.notify();
            }
            let disconnected = result
                .as_ref()
                .is_err_and(|error| error.kind == ErrorKind::Disconnected);
            let db = if disconnected {
                None
            } else {
                db.settle().await.map(Box::new)
            };
            drop(send.send(result));
            db
        });
        *slot = Slot::Busy(worker);
        Ok(Started { outcome })
    }

    pub(crate) async fn call<T: Send + 'static>(&self, guard: Guard, job: Job<T>) -> Result<T> {
        let mut abandoned = CancelOnDrop(Some(guard.cancel.clone()));
        let result = self.start(guard, job).await?.finish().await;
        abandoned.0 = None;
        result
    }

    pub(crate) fn request_stop(&self) {
        if let Ok(active) = self.active.lock()
            && let Some(cancel) = active.as_ref()
        {
            cancel.request();
        }
    }

    pub(crate) async fn close(&self) -> Result<()> {
        self.request_stop();
        let mut slot = self.slot.lock().await;
        match Self::idle(&mut slot).await {
            Ok(mut db) => db.client.close_connection().await.map_err(from_tds),
            Err(error) if error.kind == ErrorKind::Disconnected => Ok(()),
            Err(error) => Err(error),
        }
    }
}
