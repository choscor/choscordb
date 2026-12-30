mod search;
pub use search::SqliteSearch;
mod structure;
pub use structure::SqliteStructure;
mod columns;
mod measure;
mod metadata;
mod object_data;
mod restore;
mod worker;
use async_trait::async_trait;
use choscordb_driver_api::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{mpsc, oneshot};
pub struct SqliteDriver;
type Reply<T> = oneshot::Sender<Result<T>>;
struct Started {
    reader: Arc<dyn DeferredReader>,
    id: u32,
    columns: Vec<Column>,
    summary: QuerySummary,
}
type ObjectOperation = Box<dyn FnOnce(&rusqlite::Connection, &worker::Hooks) + Send>;
enum Command {
    IdleState(Reply<Option<IdleTransactionState>>),
    Object(ObjectOperation),
    Execute(String, QueryOptions, usize, Reply<Started>),
    Fetch(u32, PageSize, usize, Reply<ResultPage>),
    Load(u32, Handle, Reply<Value>),
    Finish(u32, Reply<()>),
    Metadata(Option<ObjectId>, Option<CatalogWindow>, Reply<MetadataPage>),
    ObjectGraph(ObjectId, Reply<ObjectGraph>),
    Ddl(ObjectId, Reply<String>),
    Edit(EditStream, Reply<EditBatchSummary>),
    EditTarget(ObjectId, Reply<EditTarget>),
    EditQuery(String, Vec<String>, Reply<EditQueryTarget>),
    ResultCells(
        Option<ObjectId>,
        String,
        Vec<String>,
        Reply<Vec<ResultCellMetadata>>,
    ),
    Transaction(bool, Reply<()>),
    Restore(std::path::PathBuf, Reply<()>),
    Measure(String, Reply<MeasuredSteps>),
    Close(Reply<()>),
}
fn disconnected() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "SQLite worker is closed")
}
pub(crate) fn normalize(e: rusqlite::Error) -> DriverError {
    let kind = match &e {
        rusqlite::Error::MultipleStatement => ErrorKind::Unsupported,
        rusqlite::Error::SqliteFailure(code, _)
            if code.code == rusqlite::ErrorCode::OperationInterrupted =>
        {
            ErrorKind::Cancelled
        }
        _ => ErrorKind::Query,
    };
    let mut error = DriverError::new(kind, e.to_string());
    if let rusqlite::Error::SqliteFailure(code, _) = e {
        error.vendor_code = Some(code.extended_code.to_string());
    }
    error
}
#[derive(Clone)]
struct Client(mpsc::Sender<Command>);
impl Client {
    async fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Command) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.0.try_send(make(tx)).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => {
                DriverError::new(ErrorKind::ResourceLimit, "SQLite command queue is full")
            }
            _ => disconnected(),
        })?;
        rx.await.map_err(|_| disconnected())?
    }
}
#[derive(Default)]
struct CancellationState {
    generation: u64,
    cancelled_generation: Option<u64>,
}
struct CancelSignal {
    generation: std::sync::Mutex<CancellationState>,
    interrupt: rusqlite::InterruptHandle,
    requested: Arc<AtomicBool>,
}
struct QueryCancellation {
    shared: Arc<CancelSignal>,
    generation: u64,
}
#[async_trait]
impl CancelHandle for QueryCancellation {
    async fn cancel(&self) -> Result<()> {
        let mut state = self.shared.generation.lock().map_err(|_| disconnected())?;
        if state.generation == self.generation {
            state.cancelled_generation = Some(
                state
                    .cancelled_generation
                    .map_or(self.generation, |previous| previous.max(self.generation)),
            );
            self.shared.requested.store(true, Ordering::Release);
            self.shared.interrupt.interrupt();
        } else if state.generation.checked_add(1) == Some(self.generation) {
            state.cancelled_generation = Some(self.generation);
        }
        Ok(())
    }
}
struct SqliteConnection {
    client: Client,
    cancel: Arc<CancelSignal>,
    path: std::path::PathBuf,
}
struct Cursor {
    reader: Arc<dyn DeferredReader>,
    client: Client,
    source_sql_bytes: usize,
    id: u32,
    columns: Vec<Column>,
    summary: QuerySummary,
}
#[async_trait]
impl DatabaseDriver for SqliteDriver {
    fn id(&self) -> &'static str {
        "sqlite"
    }
    fn search_dialect(&self) -> Option<&'static dyn choscordb_driver_api::SearchDialect> {
        Some(&SqliteSearch)
    }
    fn structure_dialect(&self) -> Option<&'static dyn StructureDialect> {
        Some(&SqliteStructure)
    }
    fn measured_plan_format(&self) -> Option<MeasuredPlanFormat> {
        Some(MeasuredPlanFormat::DriverSteps)
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            transactions: true,
            native_cancellation: true,
            explain_plans: true,
            ddl: true,
            ..Default::default()
        }
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        let ConnectionOptions::Sqlite { path, read_only } = options else {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "SQLite connection options required",
            ));
        };
        tokio::time::timeout(std::time::Duration::from_secs(15), async move {
            let (tx, rx) = mpsc::channel(32);
            let (ready_tx, ready_rx) = oneshot::channel();
            let listed_path = path.clone();
            std::thread::Builder::new()
                .name("choscordb-sqlite".into())
                .spawn(move || worker::run(path, read_only, rx, ready_tx))
                .map_err(|_| DriverError::new(ErrorKind::Io, "Cannot start SQLite worker"))?;
            let cancel = ready_rx.await.map_err(|_| disconnected())??;
            let connection = SqliteConnection {
                client: Client(tx),
                cancel,
                path: listed_path,
            };
            Ok(Box::new(connection) as Box<dyn Connection>)
        })
        .await
        .map_err(|_| DriverError::new(ErrorKind::Timeout, "SQLite connection timed out"))?
    }
}
struct ReadSessions(std::path::PathBuf);
#[async_trait]
impl SessionOpener for ReadSessions {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        SqliteDriver
            .connect(ConnectionOptions::Sqlite {
                path: self.0.clone(),
                read_only: true,
            })
            .await
    }
}
#[async_trait]
impl Connection for SqliteConnection {
    fn search_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        let name = self.path.to_string_lossy();
        let uri = name.starts_with("file:");
        let private = name.is_empty()
            || name == ":memory:"
            || uri && (name.contains(":memory:") || name.contains("mode=memory"));
        (!private).then(|| Arc::new(ReadSessions(self.path.clone())) as Arc<dyn SessionOpener>)
    }
    fn read_only_session_sql(&self) -> Option<&'static str> {
        Some("PRAGMA query_only = ON")
    }
    async fn restore_database(&mut self, file: &std::path::Path) -> Result<()> {
        self.client
            .request(|r| Command::Restore(file.to_path_buf(), r))
            .await
    }
    async fn list_databases(&mut self) -> Result<choscordb_driver_api::DatabaseList> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || sibling_databases(&path, &SQLITE_DATABASE_EXTENSIONS))
            .await
            .map_err(|_| DriverError::new(ErrorKind::Internal, "SQLite file listing stopped"))?
    }
    async fn inspect_result_cells(
        &mut self,
        object: Option<&ObjectId>,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<Vec<ResultCellMetadata>> {
        self.client
            .request(|r| Command::ResultCells(object.cloned(), sql.into(), result_columns, r))
            .await
    }
    async fn measure_plan(&mut self, statement: &str) -> Result<Option<MeasuredSteps>> {
        self.client
            .request(|r| Command::Measure(statement.into(), r))
            .await
            .map(Some)
    }
    async fn idle_transaction_state(&mut self) -> Result<Option<IdleTransactionState>> {
        self.client.request(Command::IdleState).await
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.client
            .request(|reply| {
                Command::Object(Box::new(move |db, _| {
                    send_reply(reply, Ok(Some(!db.is_autocommit())));
                }))
            })
            .await
    }

    async fn inspect_edit_query(
        &mut self,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        self.client
            .request(|r| Command::EditQuery(sql.into(), result_columns, r))
            .await
    }
    async fn inspect_edit_target(&mut self, object: &ObjectId) -> Result<EditTarget> {
        self.client
            .request(|r| Command::EditTarget(object.clone(), r))
            .await
    }
    async fn apply_edit_stream(&mut self, stream: EditStream) -> Result<EditBatchSummary> {
        self.client.request(|r| Command::Edit(stream, r)).await
    }
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(QueryCancellation {
            shared: self.cancel.clone(),
            generation: self
                .cancel
                .generation
                .lock()
                .map(|g| g.generation.saturating_add(1))
                .unwrap_or(u64::MAX),
        })
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        options: QueryOptions,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        if max_schema_bytes < std::mem::size_of::<Vec<Column>>() {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Result schema exceeds memory budget",
            ));
        }
        let start = self
            .client
            .request(|r| Command::Execute(sql.into(), options, max_schema_bytes, r))
            .await?;
        Ok(Box::new(Cursor {
            reader: start.reader,
            client: self.client.clone(),
            source_sql_bytes: sql.len(),
            id: start.id,
            columns: start.columns,
            summary: start.summary,
        }))
    }
    async fn open_object(
        &mut self,
        object: &ObjectId,
        time: &ObjectDataTime,
        max: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        time.require_current()?;
        object_data::open(self.client.clone(), object, max).await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        let page = self
            .client
            .request(|r| Command::Metadata(parent, None, r))
            .await?;
        Ok(page.objects)
    }
    async fn load_metadata_page(
        &mut self,
        parent: Option<ObjectId>,
        offset: u64,
        limit: u32,
    ) -> Result<MetadataPage> {
        let window = CatalogWindow::new(offset, limit)?;
        self.client
            .request(|r| Command::Metadata(parent, Some(window), r))
            .await
    }
    async fn load_object_graph(&mut self, object: &ObjectId) -> Result<ObjectGraph> {
        self.client
            .request(|r| Command::ObjectGraph(object.clone(), r))
            .await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        self.client
            .request(|r| Command::Ddl(object.clone(), r))
            .await
    }
    async fn commit(&mut self) -> Result<()> {
        self.client.request(|r| Command::Transaction(true, r)).await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.client
            .request(|r| Command::Transaction(false, r))
            .await
    }
    async fn close(&mut self) -> Result<()> {
        self.cancel.interrupt.interrupt();
        self.client.request(Command::Close).await
    }
}
#[async_trait]
impl ResultCursor for Cursor {
    fn deferred_reader(&self) -> Option<Arc<dyn DeferredReader>> {
        Some(self.reader.clone())
    }
    fn columns(&self) -> &[Column] {
        &self.columns
    }
    async fn fetch_page_bounded(&mut self, size: PageSize, max_bytes: usize) -> Result<ResultPage> {
        self.client
            .request(|r| Command::Fetch(self.id, size, max_bytes, r))
            .await
    }
    async fn load_value(&mut self, handle: Handle) -> Result<Value> {
        self.client
            .request(|r| Command::Load(self.id, handle, r))
            .await
    }
    fn retained_bytes_after_completion(&self) -> Option<usize> {
        Some(
            64 * 1024
                + self.source_sql_bytes
                + std::mem::size_of::<Self>()
                + self.columns.capacity() * std::mem::size_of::<Column>()
                + self
                    .columns
                    .iter()
                    .map(|column| {
                        column.name.capacity()
                            + column.database_type.capacity()
                            + column.timezone.as_ref().map_or(0, String::capacity)
                    })
                    .sum::<usize>(),
        )
    }
    fn summary(&self) -> QuerySummary {
        self.summary.clone()
    }
    async fn close(&mut self) -> Result<()> {
        self.client.request(|r| Command::Finish(self.id, r)).await
    }
}
impl Drop for Cursor {
    fn drop(&mut self) {
        let (tx, _) = oneshot::channel();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "drop cannot report; the worker frees the cursor when the connection closes"
        )]
        let _ = self.client.0.try_send(Command::Finish(self.id, tx));
    }
}

impl Drop for SqliteConnection {
    fn drop(&mut self) {
        self.cancel.requested.store(true, Ordering::Release);
        self.cancel.interrupt.interrupt();
        let (reply, _) = oneshot::channel();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "drop cannot report; the worker also stops when the last sender drops"
        )]
        let _ = self.client.0.try_send(Command::Close(reply));
    }
}
