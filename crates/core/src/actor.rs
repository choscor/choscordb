mod backup;
mod export;
mod sql_file;
mod table_export;
mod table_import;
use crate::{
    Event, QueryState,
    operation::{Control, perform, wait_capacity},
};
use choscordb_driver_api::*;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

pub(crate) struct Request {
    pub command: Command,
}

pub(crate) enum Command {
    SqlMode {
        request_token: u64,
    },
    Edit {
        batch: EditBatch,
        history: Option<crate::query_history::Ticket>,
        request_token: u64,
    },
    ApplyDdl {
        statements: Vec<String>,
        request_token: u64,
    },
    Explain {
        driver: GridEditDriver,
        request: crate::ExplainRequest,
        request_token: u64,
    },
    EditQuery {
        sql: String,
        result_columns: Vec<String>,
        request_token: u64,
    },
    ResultCells {
        sql: String,
        result_columns: Vec<String>,
        request_token: u64,
    },
    Catalog(CatalogRead),
    ExportTables {
        export: crate::ExportId,
        targets: Vec<crate::TableExportTarget>,
        cancellation: choscordb_export::Cancellation,
    },
    ImportTable {
        import: crate::ExportId,
        request: Box<crate::TableImportRequest>,
        cancellation: choscordb_export::Cancellation,
    },
    RunSqlFile {
        run: crate::ExportId,
        request: crate::SqlFileRun,
        cancellation: choscordb_export::Cancellation,
    },
    Backup {
        run: crate::ExportId,
        request: Box<crate::BackupRequest>,
        cancellation: choscordb_export::Cancellation,
        profile: Option<Arc<crate::profiles::ProfileBackup>>,
    },
    Export {
        export: crate::ExportId,
        query: QueryId,
        destination: std::path::PathBuf,
        format: crate::ExportFormat,
        cancellation: choscordb_export::Cancellation,
        released: watch::Receiver<bool>,
    },
    LoadValueChunk {
        query: QueryId,
        handle: Handle,
        offset: u64,
        max_bytes: usize,
        released: watch::Receiver<bool>,
    },
    LoadValue {
        query: QueryId,
        handle: Handle,
    },
    SaveValue {
        query: QueryId,
        handle: Handle,
        destination: std::path::PathBuf,
        released: watch::Receiver<bool>,
    },
    Ddl {
        object: ObjectId,
        request_token: u64,
    },
    Databases {
        request_token: u64,
    },
    SwitchDatabase {
        options: Box<ConnectionOptions>,
        backup: Option<Arc<crate::profiles::ProfileBackup>>,
        request_token: u64,
    },
    ObjectGraph {
        object: ObjectId,
        request_token: u64,
    },
    Execute {
        query: QueryId,
        sql: Arc<String>,
        object: Option<(ObjectId, ObjectDataTime)>,
        history: Option<crate::query_history::Ticket>,
        options: QueryOptions,
        cancellation: watch::Receiver<bool>,
    },
    NextResult {
        from: QueryId,
        into: QueryId,
        cancellation: watch::Receiver<bool>,
    },
    Fetch {
        query: QueryId,
        size: PageSize,
        index: Option<u64>,
        released: watch::Receiver<bool>,
    },
    ApplyResultView {
        query: QueryId,
        filters: Vec<crate::FilterCondition>,
        sort: Vec<crate::ResultSort>,
        page_size: PageSize,
        cancellation: watch::Receiver<bool>,
    },
    ClearResultView {
        query: QueryId,
    },
    Release(QueryId),
}
pub(crate) enum CatalogRead {
    Metadata {
        parent: Option<ObjectId>,
        request_token: u64,
        offset: u64,
        limit: u32,
        cache: Option<crate::metadata_cache::CacheTarget>,
    },
    EditTarget {
        object: ObjectId,
        time: ObjectDataTime,
        request_token: u64,
    },
    ObjectCells {
        object: ObjectId,
        result_columns: Vec<String>,
        request_token: u64,
    },
}
struct Active {
    page_size: PageSize,
    history: Option<crate::query_history::Ticket>,
    fetched_rows: u64,
    id: QueryId,
    _source_lease: crate::PageLease,
    completed: bool,
    cursor: Box<dyn ResultCursor>,
    cancellation: watch::Receiver<bool>,
    cancel: Arc<dyn CancelHandle>,
    started: Instant,
    deadline: Option<Instant>,
}
async fn end_queued_history(
    commands: &mut mpsc::Receiver<Request>,
    events: &EventSink,
) -> Vec<QueryId> {
    commands.close();
    let mut queued = Vec::new();
    while let Ok(command) = commands.try_recv() {
        if let Command::Execute {
            query, mut history, ..
        } = command.command
        {
            if let Some(history) = &mut history {
                history.bind_events(events.clone());
                history.fail(ErrorKind::Disconnected).await;
            }
            queued.push(query);
        }
    }
    queued
}
async fn fail_queued_queries(queued: Vec<QueryId>, events: &EventSink) {
    for query in queued {
        failure(
            events,
            query,
            DriverError::new(ErrorKind::Disconnected, "Connection closed"),
        )
        .await;
    }
}
#[derive(Clone)]
pub(crate) struct EventSink {
    sender: crate::event_channel::EventSender,
    shutdown: watch::Receiver<bool>,
    query_states: Arc<std::sync::Mutex<HashMap<QueryId, QueryState>>>,
    diagnostics: Option<crate::DiagnosticsSlot>,
    diagnostic_driver: choscordb_diagnostics::Driver,
}
impl EventSink {
    #[cfg(test)]
    pub(crate) fn new(
        sender: crate::event_channel::EventSender,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            sender,
            shutdown,
            query_states: Arc::default(),
            diagnostics: None,
            diagnostic_driver: choscordb_diagnostics::Driver::Unknown,
        }
    }
    fn with_diagnostics(
        sender: crate::event_channel::EventSender,
        shutdown: watch::Receiver<bool>,
        diagnostics: crate::DiagnosticsSlot,
        driver: &str,
    ) -> Self {
        let diagnostic_driver = match driver {
            "sqlite" => choscordb_diagnostics::Driver::SQLite,
            "postgres" | "postgresql" => choscordb_diagnostics::Driver::PostgreSQL,
            "mysql" => choscordb_diagnostics::Driver::MySQL,
            "mariadb" => choscordb_diagnostics::Driver::MariaDB,
            "oracle" => choscordb_diagnostics::Driver::Oracle,
            "sqlserver" => choscordb_diagnostics::Driver::SQLServer,
            "duckdb" => choscordb_diagnostics::Driver::DuckDB,
            "clickhouse" => choscordb_diagnostics::Driver::ClickHouse,
            _ => choscordb_diagnostics::Driver::Unknown,
        };
        Self {
            sender,
            shutdown,
            query_states: Arc::default(),
            diagnostics: Some(diagnostics),
            diagnostic_driver,
        }
    }
    pub(crate) async fn send(&self, event: Event) {
        send(self, event).await;
    }
    fn query_states(&self) -> std::sync::MutexGuard<'_, HashMap<QueryId, QueryState>> {
        self.query_states
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn query_state(&self, query: QueryId) -> QueryState {
        self.query_states()
            .get(&query)
            .copied()
            .unwrap_or(QueryState::Queued)
    }
    fn forget_query(&self, query: QueryId) {
        self.query_states().remove(&query);
    }
    fn record(&self, action: DiagnosticAction) {
        let Some(registry) = &self.diagnostics else {
            return;
        };
        let Ok(slot) = registry.try_read() else {
            return;
        };
        let Some(service) = slot.as_ref().cloned() else {
            return;
        };
        drop(slot);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "diagnostics are best-effort; a panic in them must not stop the connection actor"
        )]
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match action {
            DiagnosticAction::Connection(succeeded) => {
                service.observe_connection(self.diagnostic_driver, succeeded, service.open_tabs())
            }
            DiagnosticAction::Engine(event) => {
                service.observe_engine_event(event, service.open_tabs())
            }
        }));
    }
}
#[derive(Clone, Copy)]
enum DiagnosticAction {
    Connection(bool),
    Engine(choscordb_diagnostics::EngineBoundaryEvent),
}
async fn close_failed_cursor(cursor: &mut dyn ResultCursor) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the query already failed and the actor reports that failure; close only frees driver state"
    )]
    let _ = cursor.close().await;
}
fn diagnostic_action(event: &Event) -> Option<DiagnosticAction> {
    use choscordb_diagnostics::EngineBoundaryEvent as Outcome;
    let id = |query: QueryId| (u64::from(query.generation) << 32) | u64::from(query.slot);
    Some(match event {
        Event::Connected { .. } => DiagnosticAction::Connection(true),
        Event::ConnectionFailed { .. } => DiagnosticAction::Connection(false),
        Event::QueryFinished {
            query, duration, ..
        } => DiagnosticAction::Engine(Outcome::QueryFinished {
            id: id(*query),
            duration_ms: duration.as_millis().min(u128::from(u64::MAX)) as u64,
        }),
        Event::QueryFailed { query, error } => DiagnosticAction::Engine(Outcome::QueryFailed {
            id: id(*query),
            cancelled: error.kind == ErrorKind::Cancelled,
        }),
        Event::StoredPage { .. } => DiagnosticAction::Engine(Outcome::StoredPage),
        Event::ExportFinished { .. } => DiagnosticAction::Engine(Outcome::ExportFinished),
        Event::ExportFailed { .. } => DiagnosticAction::Engine(Outcome::ExportFailed),
        _ => return None,
    })
}
async fn send(events: &EventSink, event: Event) {
    if let Event::QueryState { query, state } = &event {
        let mut states = events.query_states();
        if let Some(tracked) = states.get_mut(query) {
            *tracked = *state;
        } else if crate::query_machine::starts_tracking(state) {
            states.insert(*query, *state);
        }
    }
    if let Some(action) = diagnostic_action(&event) {
        events.record(action);
    }
    let mut shutdown = events.shutdown.clone();
    tokio::select! {
        biased;
        _ = crate::operation::signalled(&mut shutdown) => {
            #[expect(clippy::let_underscore_must_use, reason = "shutdown is in progress; the receiver can already be gone")]
            let _ = events.sender.try_send(event);
        }
        permit = events.sender.reserve() => {
            if let Ok(permit) = permit {
                permit.send(event);
            }
        }
    }
}
async fn explain_plan(
    connection: &mut dyn Connection,
    driver: GridEditDriver,
    request: &crate::ExplainRequest,
) -> Result<Vec<crate::PlanNode>> {
    let sql = match request {
        crate::ExplainRequest::Query(sql) => sql,
        crate::ExplainRequest::DriverPlan(statement) => {
            let rows = connection
                .explain_plan_rows(statement)
                .await?
                .ok_or_else(|| DriverError::new(ErrorKind::Unsupported, crate::PLAN_UNSUPPORTED))?;
            return crate::parse_explain(driver, &rows)
                .map_err(|message| DriverError::new(ErrorKind::Query, message));
        }
    };
    let mut cursor = connection.execute(sql, QueryOptions::default()).await?;
    let mut rows = Vec::new();
    let read = async {
        loop {
            let page = cursor.fetch_page(PageSize::new(MAX_PAGE_SIZE)?).await?;
            rows.extend(page.rows);
            if !page.has_more || rows.len() > crate::MAX_PLAN_NODES {
                return Ok(());
            }
        }
    }
    .await;
    let closed = cursor.close().await;
    read.and(closed)?;
    crate::parse_explain(driver, &rows)
        .map_err(|message| DriverError::new(ErrorKind::Query, message))
}
pub(super) async fn execute_ddl(connection: &mut dyn Connection, sql: &str) -> Result<()> {
    let mut cursor = connection.execute(sql, QueryOptions::default()).await?;
    let outcome = cursor.fetch_page(PageSize::new(MIN_PAGE_SIZE)?).await;
    let closed = cursor.close().await;
    outcome.and(closed)
}
async fn session_ended(
    connection: &mut dyn Connection,
    shutdown: &mut watch::Receiver<bool>,
    events: &EventSink,
    id: ConnectionId,
) -> bool {
    match metadata_operation(connection.transaction_state(), shutdown).await {
        Ok(Some(active)) => {
            send(
                events,
                Event::TransactionState {
                    connection: id,
                    active,
                },
            )
            .await;
            false
        }
        Ok(None) => false,
        Err(error) => error.kind == ErrorKind::Disconnected,
    }
}
async fn metadata_operation<T>(
    operation: impl std::future::Future<Output = Result<T>>,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<T> {
    tokio::select! {
        biased;
        _ = crate::operation::signalled(shutdown) => Err(DriverError::new(
            ErrorKind::Disconnected,
            "Metadata operation interrupted by disconnect",
        )),
        result = operation => result,
    }
}
async fn result_cells(
    id: ConnectionId,
    cells: impl std::future::Future<Output = Result<Vec<ResultCellMetadata>>>,
    request_token: u64,
    shutdown: &mut watch::Receiver<bool>,
    events: &EventSink,
) -> Option<DriverError> {
    let cells = metadata_operation(cells, shutdown)
        .await
        .and_then(|columns| {
            choscordb_driver_api::check_result_cell_metadata(&columns).map(|()| columns)
        });
    let (event, error) = match cells {
        Ok(columns) => (
            Event::ResultCells {
                connection: id,
                request_token,
                columns,
            },
            None,
        ),
        Err(error) => (
            Event::ResultCellsFailed {
                connection: id,
                request_token,
                error: error.clone(),
            },
            Some(error),
        ),
    };
    send(events, event).await;
    error
}
pub(crate) async fn catalog_read(
    connection: &mut dyn Connection,
    id: ConnectionId,
    read: CatalogRead,
    shutdown: &mut watch::Receiver<bool>,
    events: &EventSink,
) -> Option<DriverError> {
    let (event, error) = match read {
        CatalogRead::ObjectCells {
            object,
            result_columns,
            request_token,
        } => {
            let cells = connection.inspect_result_cells(Some(&object), "", result_columns);
            return result_cells(id, cells, request_token, shutdown, events).await;
        }
        CatalogRead::EditTarget {
            object,
            time,
            request_token,
        } => {
            let target = async {
                if time == ObjectDataTime::Current {
                    connection.inspect_edit_target(&object).await
                } else {
                    Ok(EditTarget {
                        reason: "History rows are read-only".into(),
                        ..Default::default()
                    })
                }
            };
            match metadata_operation(target, shutdown).await {
                Ok(target) => (
                    Event::EditTarget {
                        connection: id,
                        request_token,
                        target,
                    },
                    None,
                ),
                Err(error) => (
                    Event::EditTargetFailed {
                        connection: id,
                        request_token,
                        error: error.clone(),
                    },
                    Some(error),
                ),
            }
        }
        CatalogRead::Metadata {
            parent,
            request_token,
            offset,
            limit,
            cache,
        } => {
            let page = connection.load_metadata_page(parent.clone(), offset, limit);
            match metadata_operation(page, shutdown).await {
                Ok(page) => {
                    let save = cache
                        .filter(|_| page.next_offset.is_none())
                        .map(|cache| (cache, crate::metadata_cache::saved_children(&page.objects)));
                    send(
                        events,
                        Event::Metadata {
                            connection: id,
                            parent: parent.clone(),
                            request_token,
                            objects: page.objects,
                            offset,
                            next_offset: page.next_offset,
                            cached: false,
                        },
                    )
                    .await;
                    if let Some((cache, objects)) = save
                        && let Err(error) = cache.write(parent, objects).await
                    {
                        send(
                            events,
                            Event::OperationFailed {
                                connection: id,
                                error,
                            },
                        )
                        .await;
                    }
                    return None;
                }
                Err(error) => (
                    Event::MetadataFailed {
                        connection: id,
                        parent,
                        request_token,
                        error: error.clone(),
                    },
                    Some(error),
                ),
            }
        }
    };
    send(events, event).await;
    error
}
async fn failure(events: &EventSink, query: QueryId, error: DriverError) {
    for state in crate::query_machine::failure_path(&events.query_state(query), error.kind) {
        send(events, Event::QueryState { query, state }).await;
    }
    send(events, Event::QueryFailed { query, error }).await;
}
async fn close_active(active: &mut Option<Active>, events: &EventSink) {
    if let Some(mut old) = active.take() {
        match old.cursor.close().await {
            Ok(()) if !old.completed => {
                if let Some(history) = &mut old.history {
                    let rows = if old.cursor.columns().is_empty() {
                        old.cursor.summary().affected_rows
                    } else {
                        None
                    };
                    history.finish(crate::HistoryStatus::Completed, rows).await;
                }
                old.history.take();
                send(
                    events,
                    Event::QueryState {
                        query: old.id,
                        state: QueryState::Completed { empty: false },
                    },
                )
                .await;
                send(
                    events,
                    Event::QueryFinished {
                        query: old.id,
                        duration: old.started.elapsed(),
                        summary: old.cursor.summary(),
                    },
                )
                .await;
            }
            Ok(()) => (),
            Err(error) => {
                if let Some(history) = &mut old.history {
                    history.fail(error.kind).await;
                }
                failure(events, old.id, error).await;
            }
        }
    }
}
async fn release_results(
    cache: &crate::hot_cache::HotCache,
    stores: std::collections::HashMap<QueryId, crate::store::Store>,
    views: std::collections::HashMap<QueryId, crate::store::Store>,
) {
    for query in stores.keys() {
        cache.remove(*query);
    }
    for store in stores.into_values().chain(views.into_values()) {
        store.dispose().await;
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "the actor passes each piece of connection state separately"
)]
async fn fetch_stored<T: Send + 'static>(
    current: &mut Active,
    store: &mut crate::store::Store,
    lease: T,
    size: PageSize,
    raw_limit: usize,
    cancellation: Option<&mut watch::Receiver<bool>>,
    shutdown: &mut watch::Receiver<bool>,
    grace: Duration,
    events: &EventSink,
) -> crate::operation::Outcome<(choscordb_result_store::StoredPage, T)> {
    let outcome = perform(
        current.cursor.fetch_page_bounded(size, raw_limit),
        current.cancel.clone(),
        Control {
            query: current.id,
            cancellation: cancellation.unwrap_or(&mut current.cancellation),
            shutdown,
            deadline: current.deadline,
            grace,
            events,
        },
    )
    .await;
    let result = async move {
        let page = outcome.result?;
        current.fetched_rows = current.fetched_rows.saturating_add(page.rows.len() as u64);
        let stored = store.append_reserved(page, lease).await?;
        Ok(stored)
    }
    .await;
    crate::operation::Outcome {
        result,
        poisoned: outcome.poisoned,
    }
}
async fn complete_result(current: &mut Active, events: &EventSink) {
    if current.completed {
        return;
    }
    current.completed = true;
    if let Some(history) = &mut current.history {
        let rows = if current.cursor.columns().is_empty() {
            current.cursor.summary().affected_rows
        } else {
            Some(current.fetched_rows)
        };
        history.finish(crate::HistoryStatus::Completed, rows).await;
    }
    current.history.take();
    if let Some(retained) = current.cursor.retained_bytes_after_completion()
        && crate::lease_fits(
            current._source_lease.reserved_bytes() as u64,
            retained as u64,
        )
    {
        current
            ._source_lease
            .shrink_to(retained)
            .expect("source reservation only shrinks");
    }
    send(
        events,
        Event::QueryState {
            query: current.id,
            state: crate::query_machine::result_state(
                !current.cursor.columns().is_empty(),
                current.fetched_rows,
            ),
        },
    )
    .await;
    send(
        events,
        Event::QueryFinished {
            query: current.id,
            duration: current.started.elapsed(),
            summary: current.cursor.summary(),
        },
    )
    .await;
}
fn session_probe_timeout(options: &ConnectionOptions) -> Duration {
    match options {
        ConnectionOptions::Postgres { ssh, .. }
        | ConnectionOptions::Mysql { ssh, .. }
        | ConnectionOptions::Mariadb { ssh, .. }
        | ConnectionOptions::Oracle { ssh, .. }
        | ConnectionOptions::SqlServer { ssh, .. }
        | ConnectionOptions::ClickHouse { ssh, .. } => {
            ssh.as_ref().map_or(Duration::from_secs(15), |settings| {
                Duration::from_secs(u64::from(settings.options.connect_timeout_seconds))
            })
        }
        ConnectionOptions::Sqlite { .. } | ConnectionOptions::Duckdb { .. } => {
            Duration::from_secs(15)
        }
    }
}

const MANUAL_COMMIT_UNSUPPORTED: &str = "This database has no transactions, so manual commit is not available. Each statement takes effect at once.";

async fn execute(
    connection: &mut dyn Connection,
    driver: &dyn DatabaseDriver,
    sql: &str,
    options: QueryOptions,
    max_schema_bytes: usize,
) -> Result<Box<dyn ResultCursor>> {
    if !options.auto_commit && !driver.capabilities().transactions {
        return Err(DriverError::new(
            ErrorKind::Unsupported,
            MANUAL_COMMIT_UNSUPPORTED,
        ));
    }
    connection
        .execute_bounded(sql, options, max_schema_bytes)
        .await
}

type OpenedSession = (Box<dyn Connection>, Option<String>, Option<bool>);
async fn open_session(
    driver: &dyn DatabaseDriver,
    options: ConnectionOptions,
    timeout: Duration,
    probe_timeout: Duration,
    grace: Duration,
) -> Result<OpenedSession> {
    let deadline = Instant::now() + timeout;
    let mut connection = tokio::time::timeout_at(deadline, driver.connect(options))
        .await
        .unwrap_or_else(|_| {
            Err(DriverError::new(
                ErrorKind::Timeout,
                "Connection attempt timed out",
            ))
        })?;
    let probe_deadline = deadline.min(Instant::now() + probe_timeout);
    let probed = tokio::time::timeout_at(probe_deadline, async {
        let mode = connection.sql_mode().await?;
        let transaction_active = connection.transaction_state().await?;
        Ok((mode, transaction_active))
    })
    .await
    .unwrap_or_else(|_| {
        Err(DriverError::new(
            ErrorKind::Timeout,
            "The initial connection state query timed out",
        ))
    });
    match probed {
        Ok((mode, transaction_active)) => Ok((connection, mode, transaction_active)),
        Err(mut error) => {
            let closed = match tokio::time::timeout(grace, connection.close()).await {
                Ok(Ok(())) => None,
                Ok(Err(closed)) => Some(closed.message),
                Err(_) => Some("The close timed out.".to_owned()),
            };
            if let Some(closed) = closed {
                error.message = format!("{} The connection did not close: {closed}", error.message);
            }
            Err(error)
        }
    }
}

pub(crate) async fn supervise(
    id: ConnectionId,
    events: crate::event_channel::EventSender,
    work: impl Future<Output = ()> + Send + 'static,
) {
    let Err(stopped) = tokio::spawn(work).await else {
        return;
    };
    if !stopped.is_panic() {
        return;
    }
    let failure = Event::OperationFailed {
        connection: id,
        error: DriverError::new(
            ErrorKind::Internal,
            "An internal fault closed this connection. The database can have the last change, \
             so check your data. Then connect again.",
        ),
    };
    for event in [failure, Event::Disconnected { connection: id }] {
        if events.send(event).await.is_err() {
            return;
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "the actor passes each piece of connection state separately"
)]
pub(crate) async fn run(
    id: ConnectionId,
    driver: Arc<dyn DatabaseDriver>,
    options: ConnectionOptions,
    attempt_timeout: Option<Duration>,
    mut commands: mpsc::Receiver<Request>,
    events: crate::event_channel::EventSender,
    diagnostics: crate::DiagnosticsSlot,
    mut shutdown: watch::Receiver<bool>,
    grace: Duration,
    mut store_config: choscordb_result_store::StoreConfig,
    store_directory: Option<std::path::PathBuf>,
    memory: Arc<crate::memory::Memory>,
    cache: Arc<crate::hot_cache::HotCache>,
    catalog: (Arc<crate::catalog::CatalogRoute>, mpsc::WeakSender<Request>),
) {
    let (route, fallback) = catalog;
    let events = EventSink::with_diagnostics(events, shutdown.clone(), diagnostics, driver.id());
    let probe_timeout = session_probe_timeout(&options);
    let mut backup_target = crate::BackupTarget::from_options(&options);
    let attempt_timeout = attempt_timeout.unwrap_or(probe_timeout);
    let raw_limit = memory.raw_limit();
    store_config.max_page_decoded_bytes = store_config.max_page_decoded_bytes.min(raw_limit);
    store_config.max_schema_bytes = store_config.max_schema_bytes.min(raw_limit as u64);
    let stopped = async {
        if !*shutdown.borrow() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a dropped shutdown sender also means shutdown"
            )]
            let _ = shutdown.changed().await;
        }
    };
    let opened = tokio::select! {
        biased;
        _ = stopped => None,
        opened = open_session(&*driver, options, attempt_timeout, probe_timeout, grace) => Some(opened),
    };
    let (mut connection, mode, transaction_active) = match opened {
        Some(Ok(session)) => session,
        failure => {
            let queued = end_queued_history(&mut commands, &events).await;
            send(
                &events,
                match failure {
                    Some(Err(error)) => Event::ConnectionFailed {
                        connection: id,
                        error,
                    },
                    _ => Event::Disconnected { connection: id },
                },
            )
            .await;
            fail_queued_queries(queued, &events).await;
            return;
        }
    };
    route.follow(Ok(transaction_active));
    route.start(
        &*connection,
        crate::catalog::CatalogSession {
            id,
            fallback: fallback.clone(),
            events: events.clone(),
            shutdown: shutdown.clone(),
            grace,
        },
        commands.max_capacity(),
    );
    send(
        &events,
        Event::Connected {
            connection: id,
            capabilities: driver.capabilities(),
            transaction_active,
            notices: connection.notices(),
        },
    )
    .await;
    if let Some(mode) = mode {
        send(
            &events,
            Event::SessionSqlMode {
                connection: id,
                mode,
                request_token: 0,
            },
        )
        .await;
    }
    let mut sql_active: Option<Active> = None;
    let mut object_active: Option<Active> = None;
    let mut readers = std::collections::HashMap::<QueryId, crate::deferred::Reader>::new();
    let mut stores = std::collections::HashMap::<QueryId, crate::store::Store>::new();
    let mut views = std::collections::HashMap::<QueryId, crate::store::Store>::new();
    loop {
        if *shutdown.borrow() {
            break;
        }
        let mut idle_cancellation = sql_active
            .as_ref()
            .filter(|a| !a.completed)
            .map(|a| a.cancellation.clone());
        let idle_deadline = sql_active
            .as_ref()
            .filter(|a| !a.completed)
            .and_then(|a| a.deadline);
        let idle_cancel = async {
            if let Some(receiver) = idle_cancellation.as_mut() {
                loop {
                    if *receiver.borrow_and_update() {
                        return;
                    }
                    if receiver.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            }
            std::future::pending::<()>().await;
        };
        let idle_timeout = async {
            if let Some(deadline) = idle_deadline {
                tokio::time::sleep_until(deadline).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        let mut object_stop = object_active
            .as_ref()
            .filter(|a| !a.completed)
            .map(|a| a.cancellation.clone());
        let object_deadline = object_active
            .as_ref()
            .filter(|a| !a.completed)
            .and_then(|a| a.deadline);
        let object_cancelled = async {
            if let Some(receiver) = object_stop.as_mut() {
                crate::operation::signalled(receiver).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        let object_timed_out = async {
            if let Some(deadline) = object_deadline {
                tokio::time::sleep_until(deadline).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        let mut command = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            _ = idle_cancel => {
                if let Some(mut old) = sql_active.take() {
                    let settled = tokio::time::timeout(grace, old.cancel.cancel()).await;
                    close_failed_cursor(old.cursor.as_mut()).await;
                    if let Some(history) = &mut old.history { history.fail(ErrorKind::Cancelled).await; }
                    failure(&events, old.id, DriverError::new(ErrorKind::Cancelled, "Query cancelled")).await;
                    if !matches!(settled, Ok(Ok(()))) { break; }
                }
                continue;
            }
            _ = idle_timeout => {
                if let Some(mut old) = sql_active.take() {
                    let settled = tokio::time::timeout(grace, old.cancel.cancel()).await;
                    close_failed_cursor(old.cursor.as_mut()).await;
                    if let Some(history) = &mut old.history { history.fail(ErrorKind::Timeout).await; }
                    failure(&events, old.id, DriverError::new(ErrorKind::Timeout, "Query timed out")).await;
                    if !matches!(settled, Ok(Ok(()))) { break; }
                }
                continue;
            }
            _ = object_cancelled => {
                if let Some(mut old)=object_active.take() {
                    #[expect(clippy::let_underscore_must_use, reason = "the read is reported as stopped either way; close frees the cursor next")]
                    let _ = old.cancel.cancel().await;
                    close_failed_cursor(old.cursor.as_mut()).await;
                    failure(&events,old.id,DriverError::new(ErrorKind::Cancelled,"Object read cancelled")).await;
                }
                continue;
            }
            _ = object_timed_out => {
                if let Some(mut old)=object_active.take() {
                    #[expect(clippy::let_underscore_must_use, reason = "the read is reported as stopped either way; close frees the cursor next")]
                    let _ = old.cancel.cancel().await;
                    close_failed_cursor(old.cursor.as_mut()).await;
                    failure(&events,old.id,DriverError::new(ErrorKind::Timeout,"Object read timed out")).await;
                }
                continue;
            }
            command = commands.recv() => match command {
                Some(request) => request.command,
                None => break,
            },
        };
        if let Command::Execute {
            history: Some(history),
            ..
        } = &mut command
        {
            history.bind_events(events.clone());
        }
        let object_command = match &command {
            Command::Execute {
                object: Some(_), ..
            } => true,
            Command::Fetch { query, .. }
            | Command::ApplyResultView { query, .. }
            | Command::ClearResultView { query }
            | Command::Export { query, .. }
            | Command::LoadValue { query, .. }
            | Command::LoadValueChunk { query, .. }
            | Command::SaveValue { query, .. }
            | Command::Release(query) => object_active.as_ref().is_some_and(|a| a.id == *query),
            _ => false,
        };
        let active = if object_command {
            &mut object_active
        } else {
            &mut sql_active
        };
        let statement = matches!(
            command,
            Command::Execute { object: None, .. }
                | Command::NextResult { .. }
                | Command::Fetch { .. }
                | Command::Release(_)
        );
        match command {
            Command::SqlMode { request_token } => {
                let outcome = if let Some(current) = active.as_mut() {
                    perform(
                        connection.sql_mode(),
                        current.cancel.clone(),
                        Control {
                            query: current.id,
                            cancellation: &mut current.cancellation,
                            shutdown: &mut shutdown,
                            deadline: None,
                            grace,
                            events: &events,
                        },
                    )
                    .await
                } else {
                    crate::operation::Outcome {
                        result: metadata_operation(connection.sql_mode(), &mut shutdown).await,
                        poisoned: false,
                    }
                };
                match outcome.result {
                    Ok(mode) => {
                        send(
                            &events,
                            Event::SessionSqlMode {
                                connection: id,
                                mode: mode.unwrap_or_default(),
                                request_token,
                            },
                        )
                        .await
                    }
                    Err(error) => {
                        if let Some(mut old) = active.take() {
                            if let Some(history) = &mut old.history {
                                history.fail(error.kind).await;
                            }
                            close_failed_cursor(old.cursor.as_mut()).await;
                            failure(&events, old.id, error.clone()).await;
                        }
                        send(
                            &events,
                            Event::OperationFailed {
                                connection: id,
                                error,
                            },
                        )
                        .await
                    }
                }
                if outcome.poisoned {
                    break;
                }
            }
            Command::EditQuery {
                sql,
                result_columns,
                request_token,
            } => {
                match metadata_operation(
                    connection.inspect_edit_query(&sql, result_columns),
                    &mut shutdown,
                )
                .await
                {
                    Ok(query) => {
                        send(
                            &events,
                            Event::EditQuery {
                                connection: id,
                                request_token,
                                query,
                            },
                        )
                        .await
                    }
                    Err(error) => {
                        send(
                            &events,
                            Event::EditQueryFailed {
                                connection: id,
                                request_token,
                                error,
                            },
                        )
                        .await
                    }
                }
            }
            Command::ResultCells {
                sql,
                result_columns,
                request_token,
            } => {
                let cells = connection.inspect_result_cells(None, &sql, result_columns);
                result_cells(id, cells, request_token, &mut shutdown, &events).await;
            }
            Command::Catalog(mut read) => {
                if route.in_transaction()
                    && let CatalogRead::Metadata { cache, .. } = &mut read
                {
                    *cache = None;
                }
                catalog_read(&mut *connection, id, read, &mut shutdown, &events).await;
            }
            Command::Explain {
                driver: dialect,
                request,
                request_token,
            } => {
                close_active(active, &events).await;
                let plan = if driver.capabilities().explain_plans {
                    explain_plan(connection.as_mut(), dialect, &request).await
                } else {
                    Err(DriverError::new(
                        ErrorKind::Unsupported,
                        crate::PLAN_UNSUPPORTED,
                    ))
                };
                let event = match plan {
                    Ok(nodes) => Event::ExplainReady {
                        connection: id,
                        request_token,
                        nodes,
                    },
                    Err(error) => Event::ExplainFailed {
                        connection: id,
                        request_token,
                        error,
                    },
                };
                send(&events, event).await
            }
            Command::ApplyDdl {
                statements,
                request_token,
            } => {
                close_active(active, &events).await;
                let mut affected_rows = Vec::with_capacity(statements.len());
                let mut failure = None;
                for (index, sql) in statements.iter().enumerate() {
                    match execute_ddl(connection.as_mut(), sql).await {
                        Ok(()) => affected_rows.push(0),
                        Err(mut error) => {
                            error.message = format!("Statement {}: {}", index + 1, error.message);
                            failure = Some(error.at_statement(index));
                            break;
                        }
                    }
                }
                let event = match failure {
                    None => Event::EditApplied {
                        connection: id,
                        request_token,
                        summary: EditBatchSummary { affected_rows },
                    },
                    Some(error) => Event::EditFailed {
                        connection: id,
                        request_token,
                        error,
                    },
                };
                send(&events, event).await
            }
            Command::Edit {
                batch,
                mut history,
                request_token,
            } => {
                let outcome =
                    metadata_operation(connection.apply_edit_batch(batch), &mut shutdown).await;
                if let Some(history) = &mut history {
                    history.bind_events(events.clone());
                    match &outcome {
                        Ok(summary) => {
                            let rows = summary.affected_rows.iter().sum();
                            history
                                .finish(crate::HistoryStatus::Completed, Some(rows))
                                .await;
                        }
                        Err(error) => history.fail(error.kind).await,
                    }
                }
                match outcome {
                    Ok(summary) => {
                        send(
                            &events,
                            Event::EditApplied {
                                connection: id,
                                request_token,
                                summary,
                            },
                        )
                        .await
                    }
                    Err(error) => {
                        send(
                            &events,
                            Event::EditFailed {
                                connection: id,
                                request_token,
                                error,
                            },
                        )
                        .await
                    }
                }
            }
            Command::Execute {
                query,
                sql,
                object,
                mut history,
                options,
                mut cancellation,
            } => {
                close_active(active, &events).await;
                if *cancellation.borrow() {
                    if let Some(history) = &mut history {
                        history.fail(ErrorKind::Cancelled).await;
                    }
                    failure(
                        &events,
                        query,
                        DriverError::new(ErrorKind::Cancelled, "Queued query cancelled"),
                    )
                    .await;
                    continue;
                }
                let page_size = options.page_size;
                let started = Instant::now();
                let deadline = options
                    .timeout
                    .and_then(|timeout| started.checked_add(timeout));
                let source_lease = match wait_capacity(
                    memory.acquire(query, true),
                    Some(&mut cancellation),
                    &mut shutdown,
                    deadline,
                )
                .await
                {
                    Ok(lease) => lease,
                    Err(error) => {
                        if let Some(history) = &mut history {
                            history.fail(error.kind).await;
                        }
                        failure(&events, query, error).await;
                        continue;
                    }
                };
                let mut cancel = connection.cancellation_handle();
                send(
                    &events,
                    Event::QueryState {
                        query,
                        state: QueryState::Running,
                    },
                )
                .await;
                let mut outcome = if let Some((object, time)) = object {
                    let result = metadata_operation(
                        connection.open_object(&object, &time, raw_limit),
                        &mut shutdown,
                    )
                    .await;
                    if let Ok(cursor) = &result
                        && let Some(handle) = cursor.independent_cancellation_handle()
                    {
                        cancel = handle;
                    }
                    crate::operation::Outcome {
                        result,
                        poisoned: false,
                    }
                } else {
                    perform(
                        execute(&mut *connection, &*driver, &sql, options, raw_limit),
                        cancel.clone(),
                        Control {
                            query,
                            cancellation: &mut cancellation,
                            shutdown: &mut shutdown,
                            deadline,
                            grace,
                            events: &events,
                        },
                    )
                    .await
                };
                match outcome.result {
                    Ok(mut cursor) => {
                        if let Some(reader) = cursor.deferred_reader() {
                            readers.insert(query, crate::deferred::Reader::new(reader));
                        }
                        if column_bytes(cursor.columns()) > raw_limit {
                            if let Some(history) = &mut history {
                                history.fail(ErrorKind::ResourceLimit).await;
                            }
                            close_failed_cursor(cursor.as_mut()).await;
                            failure(
                                &events,
                                query,
                                DriverError::new(
                                    ErrorKind::ResourceLimit,
                                    "Result schema exceeds memory budget",
                                ),
                            )
                            .await;
                            continue;
                        }
                        let source_lease = match crate::store::Store::create_reserved(
                            cursor.columns().to_vec(),
                            store_config.clone(),
                            store_directory.clone(),
                            source_lease,
                        )
                        .await
                        {
                            Ok((store, source_lease)) => {
                                stores.insert(query, store);
                                source_lease
                            }
                            Err(error) => {
                                close_failed_cursor(cursor.as_mut()).await;
                                if let Some(history) = &mut history {
                                    history.fail(error.kind).await;
                                }
                                failure(&events, query, error).await;
                                continue;
                            }
                        };

                        let mut schema_lease = match wait_capacity(
                            memory.acquire(query, false),
                            Some(&mut cancellation),
                            &mut shutdown,
                            deadline,
                        )
                        .await
                        {
                            Ok(lease) => lease,
                            Err(error) => {
                                close_failed_cursor(cursor.as_mut()).await;
                                if let Some(history) = &mut history {
                                    history.fail(error.kind).await;
                                }
                                failure(&events, query, error).await;
                                continue;
                            }
                        };
                        schema_lease
                            .shrink_to(raw_limit * 4)
                            .expect("schema fits transfer reservation");
                        send(
                            &events,
                            Event::Schema {
                                query,
                                columns: cursor.columns().to_vec(),
                                lease: schema_lease,
                            },
                        )
                        .await;
                        *active = Some(Active {
                            page_size,
                            history,
                            fetched_rows: 0,
                            id: query,
                            _source_lease: source_lease,
                            completed: false,
                            cursor,
                            cancellation,
                            cancel,
                            started,
                            deadline,
                        });
                    }
                    Err(error) => {
                        if let Some(history) = &mut history {
                            history.fail(error.kind).await;
                        }
                        if !outcome.poisoned {
                            outcome.poisoned =
                                session_ended(&mut *connection, &mut shutdown, &events, id).await;
                        }
                        failure(&events, query, error).await;
                    }
                }
                if outcome.poisoned {
                    break;
                }
            }
            Command::NextResult {
                from,
                into: query,
                cancellation,
            } => {
                let Some(current) = active.as_mut().filter(|a| a.id == from) else {
                    failure(
                        &events,
                        query,
                        DriverError::new(ErrorKind::StaleHandle, "Result cursor is unavailable"),
                    )
                    .await;
                    continue;
                };
                if current.completed {
                    current.deadline = None;
                }
                current.id = query;
                current.cancellation = cancellation;
                let outcome = perform(
                    current.cursor.next_result_set(),
                    current.cancel.clone(),
                    Control {
                        query,
                        cancellation: &mut current.cancellation,
                        shutdown: &mut shutdown,
                        deadline: current.deadline,
                        grace,
                        events: &events,
                    },
                )
                .await;
                match outcome.result {
                    Ok(true) => {
                        let columns = current.cursor.columns().to_vec();
                        let result = async {
                            if column_bytes(&columns) > raw_limit {
                                return Err(DriverError::new(
                                    ErrorKind::ResourceLimit,
                                    "Result schema exceeds memory budget",
                                ));
                            }
                            let lease = wait_capacity(
                                memory.acquire(query, false),
                                Some(&mut current.cancellation),
                                &mut shutdown,
                                current.deadline,
                            )
                            .await?;
                            let (store, mut lease) = crate::store::Store::create_reserved(
                                columns.clone(),
                                store_config.clone(),
                                store_directory.clone(),
                                lease,
                            )
                            .await?;
                            stores.insert(query, store);
                            current.completed = false;
                            current.fetched_rows = 0;
                            lease
                                .shrink_to(raw_limit * 4)
                                .expect("schema fits transfer reservation");
                            send(
                                &events,
                                Event::QueryState {
                                    query,
                                    state: QueryState::Running,
                                },
                            )
                            .await;
                            send(
                                &events,
                                Event::Schema {
                                    query,
                                    columns,
                                    lease,
                                },
                            )
                            .await;
                            Ok(())
                        }
                        .await;
                        if let Err(error) = result {
                            failure(&events, query, error).await;
                        }
                    }
                    Ok(false) => {
                        current.completed = true;
                        send(
                            &events,
                            Event::QueryState {
                                query,
                                state: crate::query_machine::result_state(false, 0),
                            },
                        )
                        .await;
                        send(
                            &events,
                            Event::QueryFinished {
                                query,
                                duration: current.started.elapsed(),
                                summary: current.cursor.summary(),
                            },
                        )
                        .await
                    }
                    Err(error) => failure(&events, query, error).await,
                }
                if outcome.poisoned {
                    break;
                }
            }
            Command::Fetch {
                query,
                size,
                index,
                mut released,
            } => {
                let Some(store) = stores.get_mut(&query) else {
                    failure(
                        &events,
                        query,
                        DriverError::new(ErrorKind::StaleHandle, "Stored result is unavailable"),
                    )
                    .await;
                    continue;
                };
                let view_active = views.contains_key(&query);
                let count = match if view_active {
                    views.get(&query).unwrap().count()
                } else {
                    store.count()
                } {
                    Ok(count) => count,
                    Err(error) => {
                        failure(&events, query, error).await;
                        continue;
                    }
                };
                let live = active.as_mut().filter(|a| a.id == query && !a.completed);
                let deadline = live.as_ref().and_then(|a| a.deadline);
                let cancellation = live.map_or(&mut released, |a| &mut a.cancellation);
                let lease = match wait_capacity(
                    memory.acquire(query, false),
                    Some(cancellation),
                    &mut shutdown,
                    deadline,
                )
                .await
                {
                    Ok(lease) => lease,
                    Err(error) => {
                        if let Some(mut old) = active.take_if(|a| a.id == query && !a.completed) {
                            let settled = tokio::time::timeout(grace, old.cancel.cancel()).await;
                            close_failed_cursor(old.cursor.as_mut()).await;
                            failure(&events, query, error).await;
                            if !matches!(settled, Ok(Ok(()))) {
                                break;
                            }
                        } else {
                            failure(&events, query, error).await;
                        }
                        continue;
                    }
                };
                if let Some(index) = index {
                    if index < count {
                        let read = if view_active {
                            views
                                .get_mut(&query)
                                .unwrap()
                                .read_reserved(index, lease)
                                .await
                                .map(|(stored, lease)| {
                                    (stored.first_row, Arc::new(stored.page), lease)
                                })
                        } else if let Some((first_row, page)) = cache.read(query, index) {
                            Ok((first_row, page, lease))
                        } else {
                            store
                                .read_reserved(index, lease)
                                .await
                                .map(|(stored, lease)| {
                                    let page = Arc::new(stored.page);
                                    cache.insert(&memory, query, stored.first_row, &page);
                                    (stored.first_row, page, lease)
                                })
                        };
                        match read {
                            Ok((first_row, mut page, lease)) => {
                                let has_more = index + 1 < count
                                    || (page.has_more
                                        && active
                                            .as_ref()
                                            .is_some_and(|a| a.id == query && !a.completed));
                                if page.has_more != has_more {
                                    Arc::make_mut(&mut page).has_more = has_more;
                                }
                                send(
                                    &events,
                                    Event::StoredPage {
                                        query,
                                        first_row,
                                        page,
                                        lease,
                                    },
                                )
                                .await;
                            }
                            Err(error) => failure(&events, query, error).await,
                        }
                        continue;
                    }
                    if index > count {
                        failure(
                            &events,
                            query,
                            DriverError::new(
                                ErrorKind::InvalidInput,
                                "Page ordinal skips unfetched rows",
                            ),
                        )
                        .await;
                        continue;
                    }
                }

                let Some(current) = active.as_mut().filter(|a| a.id == query) else {
                    failure(
                        &events,
                        query,
                        DriverError::new(ErrorKind::StaleHandle, "Result cursor is closed"),
                    )
                    .await;
                    continue;
                };
                if current.completed {
                    failure(
                        &events,
                        query,
                        DriverError::new(
                            ErrorKind::InvalidInput,
                            "No page exists beyond the completed result",
                        ),
                    )
                    .await;
                    continue;
                }
                let outcome = fetch_stored(
                    current,
                    store,
                    lease,
                    size,
                    raw_limit,
                    None,
                    &mut shutdown,
                    grace,
                    &events,
                )
                .await;
                match outcome.result {
                    Ok((stored, lease)) => {
                        let finished = !stored.page.has_more;
                        let first_row = stored.first_row;
                        let page = Arc::new(stored.page);
                        cache.insert(&memory, query, first_row, &page);
                        if index.is_some() {
                            send(
                                &events,
                                Event::StoredPage {
                                    query,
                                    first_row,
                                    page,
                                    lease,
                                },
                            )
                            .await;
                        } else {
                            send(&events, Event::Page { query, page, lease }).await;
                        }
                        if finished {
                            complete_result(current, &events).await;
                        }
                    }
                    Err(error) => {
                        if let Some(current) = active.as_mut()
                            && let Some(history) = &mut current.history
                        {
                            history.fail(error.kind).await;
                        }
                        failure(&events, query, error).await;
                        if let Some(mut old) = active.take() {
                            close_failed_cursor(old.cursor.as_mut()).await;
                        }
                    }
                }
                if outcome.poisoned {
                    break;
                }
            }
            Command::ApplyResultView {
                query,
                filters,
                sort,
                page_size,
                cancellation,
            } => {
                let result = async {
                    let store = stores.get_mut(&query).ok_or_else(|| {
                        DriverError::new(ErrorKind::StaleHandle, "Stored result is unavailable")
                    })?;
                    if let Some(current) = active.as_mut().filter(|a| a.id == query && !a.completed)
                    {
                        loop {
                            if *cancellation.borrow() {
                                return Err(DriverError::new(
                                    ErrorKind::Cancelled,
                                    "Result view cancelled",
                                ));
                            }
                            let outcome = fetch_stored(
                                current,
                                store,
                                (),
                                current.page_size,
                                raw_limit,
                                None,
                                &mut shutdown,
                                grace,
                                &events,
                            )
                            .await;
                            let stored = outcome.result?.0;
                            send(
                                &events,
                                Event::ResultViewProgress {
                                    query,
                                    scanned_rows: current.fetched_rows,
                                    buffered_rows: 0,
                                },
                            )
                            .await;
                            if *cancellation.borrow() {
                                return Err(DriverError::new(
                                    ErrorKind::Cancelled,
                                    "Result view cancelled",
                                ));
                            }
                            if !stored.page.has_more {
                                complete_result(current, &events).await;
                                break;
                            }
                            if outcome.poisoned {
                                return Err(DriverError::new(
                                    ErrorKind::Internal,
                                    "Result cursor could not be settled",
                                ));
                            }
                        }
                    }
                    let count = store.count()?;
                    let columns = store.schema_reserved(()).await?.0;
                    let predicates =
                        crate::result_predicate::Predicates::new(&columns, &filters, raw_limit)?;
                    for sort in &sort {
                        let column = columns.get(sort.column).ok_or_else(|| {
                            DriverError::new(ErrorKind::InvalidInput, "Sort column is out of range")
                        })?;
                        if column.database_type.to_ascii_uppercase().contains("JSON") {
                            return Err(DriverError::new(
                                ErrorKind::InvalidInput,
                                "JSON columns cannot be sorted safely",
                            ));
                        }
                    }
                    let committed_disk_bytes = store
                        .disk_bytes()?
                        .checked_add(
                            views
                                .get(&query)
                                .map(crate::store::Store::disk_bytes)
                                .transpose()?
                                .unwrap_or_default(),
                        )
                        .ok_or_else(|| {
                            DriverError::new(
                                ErrorKind::ResourceLimit,
                                "Result view disk budget overflow",
                            )
                        })?;
                    let view_disk_bytes = store_config
                        .max_disk_bytes
                        .checked_sub(committed_disk_bytes)
                        .ok_or_else(|| {
                            DriverError::new(
                                ErrorKind::ResourceLimit,
                                "Result view exceeds the aggregate result-store disk budget",
                            )
                        })?;
                    let mut view_store_config = store_config.clone();
                    view_store_config.max_disk_bytes = view_disk_bytes;
                    let mut direct_view = if sort.is_empty() {
                        Some(
                            crate::store::Store::create_reserved(
                                columns.clone(),
                                view_store_config.clone(),
                                store_directory.clone(),
                                (),
                            )
                            .await?
                            .0,
                        )
                    } else {
                        None
                    };
                    let mut sorter = if sort.is_empty() {
                        None
                    } else {
                        Some(
                            crate::store::SortedRows::new(
                                sort.iter().map(|sort| sort.direction).collect(),
                                view_disk_bytes,
                                raw_limit,
                                store_directory.clone(),
                            )
                            .await?,
                        )
                    };
                    let mut pending =
                        crate::result_view::PageRows::with_capacity(page_size.get() as usize);
                    let mut direct_page_index = 0_u64;
                    let mut row_count = 0_u64;
                    let mut sort_samples: Vec<Option<Value>> = vec![None; sort.len()];
                    for index in 0..count {
                        if *cancellation.borrow() {
                            return Err(DriverError::new(
                                ErrorKind::Cancelled,
                                "Result view cancelled",
                            ));
                        }
                        let stored = store.read_reserved(index, ()).await?.0;
                        let scanned_rows = stored.first_row + stored.page.rows.len() as u64;
                        let mut sorted_batch = Vec::new();
                        for row in stored.page.rows {
                            let mut sort_key = Vec::with_capacity(sort.len());
                            for (sort, sample) in sort.iter().zip(sort_samples.iter_mut()) {
                                crate::result_view::validate_sort_value(&row, *sort)?;
                                let value = crate::result_view::sort_key(
                                    &row[sort.column],
                                    &columns[sort.column].database_type,
                                )?;
                                if !matches!(&value, Value::Null) {
                                    if let Some(sample) = sample {
                                        crate::result_view::sort_compare(
                                            sample,
                                            &value,
                                            sort.direction,
                                        )?;
                                    } else {
                                        *sample = Some(value.clone());
                                    }
                                }
                                sort_key.push(value);
                            }
                            if predicates.row_matches(&row, &filters)? {
                                row_count = row_count.checked_add(1).ok_or_else(|| {
                                    DriverError::new(
                                        ErrorKind::ResourceLimit,
                                        "Result view row count overflow",
                                    )
                                })?;
                                if !sort.is_empty() {
                                    sorted_batch.push((sort_key, row));
                                } else {
                                    if pending.len() == page_size.get() as usize {
                                        direct_view
                                            .as_mut()
                                            .expect("direct view exists without a sort")
                                            .append_reserved(
                                                ResultPage {
                                                    index: direct_page_index,
                                                    rows: pending.take(),
                                                    has_more: true,
                                                },
                                                (),
                                            )
                                            .await?;
                                        direct_page_index += 1;
                                    }
                                    pending.push(row);
                                    if pending.len() > 1 && pending.estimated_bytes() > raw_limit {
                                        let overflow = pending.pop().expect("pending is nonempty");
                                        direct_view
                                            .as_mut()
                                            .expect("direct view exists without a sort")
                                            .append_reserved(
                                                ResultPage {
                                                    index: direct_page_index,
                                                    rows: pending.take(),
                                                    has_more: true,
                                                },
                                                (),
                                            )
                                            .await?;
                                        direct_page_index += 1;
                                        pending.push(overflow);
                                    }
                                }
                            }
                        }
                        let buffered_rows = if sorter.is_some() {
                            sorted_batch.len() as u64
                        } else {
                            pending.len() as u64
                        };
                        if let Some(sorter) = &mut sorter {
                            sorter.insert(sorted_batch).await?;
                        }
                        send(
                            &events,
                            Event::ResultViewProgress {
                                query,
                                scanned_rows,
                                buffered_rows,
                            },
                        )
                        .await;
                    }
                    let view = if let Some(sorter) = sorter {
                        sorter
                            .finish(
                                columns,
                                view_store_config.clone(),
                                store_directory.clone(),
                                page_size.get() as usize,
                                cancellation.clone(),
                            )
                            .await?
                    } else {
                        let mut view = direct_view.expect("direct view exists without a sort");
                        view.append_reserved(
                            ResultPage {
                                index: direct_page_index,
                                rows: pending.into_rows(),
                                has_more: false,
                            },
                            (),
                        )
                        .await?;
                        view
                    };
                    if let Some(previous) = views.remove(&query) {
                        previous.dispose().await;
                    }
                    views.insert(query, view);
                    Ok(row_count)
                }
                .await;
                match result {
                    Ok(rows) => send(&events, Event::ResultViewApplied { query, rows }).await,
                    Err(error) => send(&events, Event::ResultViewFailed { query, error }).await,
                }
            }
            Command::ClearResultView { query } => {
                if let Some(view) = views.remove(&query) {
                    view.dispose().await;
                }
                match stores.get(&query).and_then(|store| store.rows().ok()) {
                    Some(rows) => send(&events, Event::ResultViewApplied { query, rows }).await,
                    None => {
                        send(
                            &events,
                            Event::ResultViewFailed {
                                query,
                                error: DriverError::new(
                                    ErrorKind::StaleHandle,
                                    "Stored result is unavailable",
                                ),
                            },
                        )
                        .await
                    }
                }
            }
            Command::Export {
                export,
                query,
                destination,
                format,
                cancellation,
                released,
            } => {
                let export_stores = if views.contains_key(&query) {
                    &mut views
                } else {
                    &mut stores
                };
                let poisoned = export::run(
                    export,
                    query,
                    destination,
                    format,
                    cancellation,
                    released,
                    export_stores,
                    &readers,
                    active,
                    &memory,
                    &events,
                    &shutdown,
                    grace,
                )
                .await;
                if poisoned {
                    break;
                }
            }
            Command::LoadValueChunk {
                query,
                handle,
                offset,
                max_bytes,
                mut released,
            } => {
                let result = async {
                    if !(1..=MAX_VALUE_CHUNK_BYTES).contains(&max_bytes) {
                        return Err(DriverError::new(
                            ErrorKind::ResourceLimit,
                            "Invalid value chunk size",
                        ));
                    }
                    let reader = readers
                        .get(&query)
                        .ok_or_else(|| {
                            DriverError::new(
                                ErrorKind::StaleHandle,
                                "Original value reader is unavailable",
                            )
                        })?
                        .clone();
                    let lease = wait_capacity(
                        memory.acquire(query, false),
                        Some(&mut released),
                        &mut shutdown,
                        None,
                    )
                    .await?;
                    reader
                        .read(handle, offset, max_bytes.min(memory.raw_limit()), lease)
                        .await
                }
                .await;
                match result {
                    Ok((chunk, lease)) => {
                        send(
                            &events,
                            Event::ValueChunk {
                                query,
                                handle,
                                chunk,
                                lease,
                            },
                        )
                        .await
                    }
                    Err(error) => {
                        send(
                            &events,
                            Event::ValueChunkFailed {
                                query,
                                handle,
                                offset,
                                error,
                            },
                        )
                        .await
                    }
                }
            }
            Command::SaveValue {
                query,
                handle,
                destination,
                released,
            } => {
                let event = match readers.get(&query).cloned() {
                    Some(reader) => {
                        let events = events.clone();
                        let memory = memory.clone();
                        let max_bytes = MAX_VALUE_CHUNK_BYTES.min(memory.raw_limit());
                        let mut closing = shutdown.clone();
                        let mut waiting = released.clone();
                        tokio::spawn(async move {
                            let lease = wait_capacity(
                                memory.acquire(query, false),
                                Some(&mut waiting),
                                &mut closing,
                                None,
                            )
                            .await;
                            let saved = match lease {
                                Ok(lease) => {
                                    let stopped = move || *released.borrow() || *closing.borrow();
                                    reader
                                        .save(handle, destination, max_bytes, stopped, lease)
                                        .await
                                }
                                Err(error) => Err(error),
                            };
                            let event = match saved {
                                Ok(bytes) => Event::ValueSaved {
                                    query,
                                    handle,
                                    bytes,
                                },
                                Err(error) => Event::ValueSaveFailed {
                                    query,
                                    handle,
                                    error,
                                },
                            };
                            send(&events, event).await;
                        });
                        None
                    }
                    None => Some(Event::ValueSaveFailed {
                        query,
                        handle,
                        error: DriverError::new(
                            ErrorKind::StaleHandle,
                            "Original value reader is unavailable",
                        ),
                    }),
                };
                if let Some(event) = event {
                    send(&events, event).await;
                }
            }
            Command::LoadValue { query, handle } => {
                if let Some(current) = active.as_mut().filter(|a| a.id == query) {
                    match current.cursor.load_value(handle).await {
                        Ok(value) => {
                            send(
                                &events,
                                Event::Value {
                                    query,
                                    handle,
                                    value,
                                },
                            )
                            .await
                        }
                        Err(error) => failure(&events, query, error).await,
                    }
                } else {
                    failure(
                        &events,
                        query,
                        DriverError::new(ErrorKind::StaleHandle, "Result cursor is closed"),
                    )
                    .await;
                }
            }
            Command::Ddl {
                object,
                request_token,
            } => match metadata_operation(connection.object_ddl(&object), &mut shutdown).await {
                Ok(ddl) => {
                    send(
                        &events,
                        Event::Ddl {
                            connection: id,
                            object,
                            request_token,
                            ddl,
                        },
                    )
                    .await
                }
                Err(error) => {
                    send(
                        &events,
                        if request_token == 0 {
                            Event::OperationFailed {
                                connection: id,
                                error,
                            }
                        } else {
                            Event::DdlFailed {
                                connection: id,
                                object,
                                request_token,
                                error,
                            }
                        },
                    )
                    .await
                }
            },
            Command::ExportTables {
                export,
                targets,
                cancellation,
            } => {
                close_active(active, &events).await;
                table_export::run(
                    connection.as_mut(),
                    export,
                    targets,
                    cancellation,
                    &events,
                    &shutdown,
                )
                .await
            }
            Command::ImportTable {
                import,
                request,
                cancellation,
            } => {
                close_active(active, &events).await;
                table_import::run(
                    connection.as_mut(),
                    import,
                    *request,
                    cancellation,
                    &events,
                    &shutdown,
                )
                .await
            }
            Command::RunSqlFile {
                run,
                request,
                cancellation,
            } => {
                close_active(active, &events).await;
                sql_file::run(
                    connection.as_mut(),
                    run,
                    request,
                    cancellation,
                    &events,
                    &shutdown,
                )
                .await
            }
            Command::Backup {
                run,
                request,
                cancellation,
                profile,
            } => {
                close_active(active, &events).await;
                backup::run(
                    connection.as_mut(),
                    (&backup_target, profile.as_deref()),
                    run,
                    *request,
                    cancellation,
                    &events,
                    &shutdown,
                )
                .await
            }
            Command::SwitchDatabase {
                options,
                backup,
                request_token,
            } => {
                let blocked = match metadata_operation(
                    connection.transaction_state(),
                    &mut shutdown,
                )
                .await
                {
                    Ok(Some(true)) => Some(DriverError::new(
                        ErrorKind::InvalidInput,
                        "Commit or roll back the open transaction before you switch the database.",
                    )),
                    Ok(_) => None,
                    Err(error) => Some(error),
                };
                let next_target = crate::BackupTarget::from_options(&options);
                let kept = match &backup {
                    Some(backup) => backup.snapshot().map(Some),
                    None => Ok(None),
                };
                let opened = match (blocked, &kept) {
                    (Some(error), _) => Err(error),
                    (None, Err(error)) => Err(error.clone()),
                    (None, Ok(_)) => tokio::select! {
                        biased;
                        _ = crate::operation::signalled(&mut shutdown) => break,
                        opened = open_session(&*driver, *options, attempt_timeout, probe_timeout, grace) => opened,
                    },
                };
                let (next, mode, transaction_active) = match opened {
                    Ok(session) => session,
                    Err(mut error) => {
                        if let (Some(backup), Ok(Some(target))) = (&backup, kept)
                            && let Err(restore) = backup.restore(target)
                        {
                            error.message = format!("{} {}", error.message, restore.message);
                        }
                        send(
                            &events,
                            Event::DatabaseSwitchFailed {
                                connection: id,
                                request_token,
                                error,
                            },
                        )
                        .await;
                        continue;
                    }
                };
                close_active(&mut sql_active, &events).await;
                close_active(&mut object_active, &events).await;
                let mut previous = std::mem::replace(&mut connection, next);
                if let Ok(Err(error)) = tokio::time::timeout(grace, previous.close()).await {
                    send(
                        &events,
                        Event::OperationFailed {
                            connection: id,
                            error,
                        },
                    )
                    .await;
                }
                backup_target = next_target;
                route.follow(Ok(transaction_active));
                route.start(
                    &*connection,
                    crate::catalog::CatalogSession {
                        id,
                        fallback: fallback.clone(),
                        events: events.clone(),
                        shutdown: shutdown.clone(),
                        grace,
                    },
                    commands.max_capacity(),
                );
                send(
                    &events,
                    Event::DatabaseSwitched {
                        connection: id,
                        request_token,
                        transaction_active,
                        notices: connection.notices(),
                    },
                )
                .await;
                if let Some(mode) = mode {
                    send(
                        &events,
                        Event::SessionSqlMode {
                            connection: id,
                            mode,
                            request_token: 0,
                        },
                    )
                    .await;
                }
            }
            Command::Databases { request_token } => {
                let event =
                    match metadata_operation(connection.list_databases(), &mut shutdown).await {
                        Ok(databases) => Event::Databases {
                            connection: id,
                            request_token,
                            databases,
                        },
                        Err(error) => Event::DatabasesFailed {
                            connection: id,
                            request_token,
                            error,
                        },
                    };
                send(&events, event).await
            }
            Command::ObjectGraph {
                object,
                request_token,
            } => {
                match metadata_operation(connection.load_object_graph(&object), &mut shutdown).await
                {
                    Ok(graph) => {
                        send(
                            &events,
                            Event::ObjectGraph {
                                connection: id,
                                object,
                                request_token,
                                graph,
                            },
                        )
                        .await
                    }
                    Err(error) => {
                        send(
                            &events,
                            Event::ObjectGraphFailed {
                                connection: id,
                                object,
                                request_token,
                                error,
                            },
                        )
                        .await
                    }
                }
            }
            Command::Release(query) => {
                stores.remove(&query);
                views.remove(&query);
                readers.remove(&query);
                cache.remove(query);
                if active.as_ref().is_some_and(|a| a.id == query) {
                    close_active(active, &events).await;
                }
                events.forget_query(query);
            }
        }
        if statement && sql_active.as_ref().is_none_or(|a| a.completed) {
            let state = metadata_operation(connection.transaction_state(), &mut shutdown).await;
            if let Err(error) = &state {
                if error.kind == ErrorKind::Disconnected {
                    break;
                }
                send(
                    &events,
                    Event::OperationFailed {
                        connection: id,
                        error: error.clone(),
                    },
                )
                .await;
            }
            route.follow(state);
        }
    }
    commands.close();
    if let Some(old) = sql_active.as_ref() {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "actor shutdown; the connection closes next and no caller is left to report to"
        )]
        let _ = tokio::time::timeout(grace, old.cancel.cancel()).await;
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "actor shutdown; no caller is left to report a close failure to"
    )]
    let _ = tokio::time::timeout(grace, connection.close()).await;
    drop(connection);
    if let Some(mut old) = sql_active.take() {
        if let Some(history) = &mut old.history {
            history.fail(ErrorKind::Disconnected).await;
        }
        old.history.take();
        failure(
            &events,
            old.id,
            DriverError::new(ErrorKind::Disconnected, "Connection closed"),
        )
        .await;
    }
    if let Some(old) = object_active.take() {
        failure(
            &events,
            old.id,
            DriverError::new(ErrorKind::Disconnected, "Connection closed"),
        )
        .await;
    }
    let queued = end_queued_history(&mut commands, &events).await;
    fail_queued_queries(queued, &events).await;
    release_results(&cache, stores, views).await;
    send(&events, Event::Disconnected { connection: id }).await;
}

fn column_bytes(columns: &[Column]) -> usize {
    columns
        .iter()
        .fold(std::mem::size_of::<Vec<Column>>(), |total, column| {
            total
                .saturating_add(std::mem::size_of::<Column>())
                .saturating_add(column.name.capacity())
                .saturating_add(column.database_type.capacity())
                .saturating_add(column.timezone.as_ref().map_or(0, String::capacity))
        })
}

#[cfg(test)]
mod diagnostics_tests {
    use super::*;

    #[test]
    fn concurrent_service_read_does_not_drop_an_engine_outcome() {
        let root = tempfile::tempdir().unwrap();
        let service = Arc::new(choscordb_diagnostics::Service::new(
            root.path(),
            "1.2.3",
            "test",
        ));
        assert!(service.start());
        let slot = Arc::new(std::sync::RwLock::new(Some(Arc::clone(&service))));
        let (sender, _receiver) = crate::event_channel::event_channel(1);
        let (_shutdown_sender, shutdown) = watch::channel(false);
        let sink = EventSink::with_diagnostics(sender, shutdown, Arc::clone(&slot), "sqlite");
        let reader = slot.read().unwrap();
        std::thread::spawn(move || sink.record(DiagnosticAction::Connection(true)))
            .join()
            .unwrap();
        drop(reader);
        assert_eq!(
            service
                .preview()
                .category_counts
                .get("connection_succeeded"),
            Some(&1)
        );
        service.stop();
    }
}
#[cfg(test)]
mod query_state_tests {
    use super::*;

    #[tokio::test]
    async fn a_settled_state_after_release_is_not_tracked() {
        let (sender, _receiver) = crate::event_channel::event_channel(8);
        let (_shutdown_sender, shutdown) = watch::channel(false);
        let sink = EventSink::new(sender, shutdown);
        let query = QueryId {
            slot: 1,
            generation: 1,
        };
        let state = |state| Event::QueryState { query, state };
        send(&sink, state(QueryState::Running)).await;
        assert_eq!(sink.query_state(query), QueryState::Running);
        sink.forget_query(query);
        send(&sink, state(QueryState::Completed { empty: false })).await;
        assert!(sink.query_states().is_empty());
    }
}
