mod search;
pub use search::DuckDbSearch;
mod catalog;
mod confined;
mod copy;
mod data_file;
mod ddl;
mod editing;
mod error;
mod execute;
#[expect(
    unsafe_code,
    reason = "the DuckDB C API is a foreign function interface; this module is its only user"
)]
mod ffi;
mod graph;
mod library;
mod object;
mod object_data;
mod restore;
mod session;
mod structure;
mod value;

pub use data_file::{DataFileView, data_file_view};
pub use library::{EngineRelease, engine_installed, unsupported_platform};

use async_trait::async_trait;
use choscordb_driver_api::{
    CallGuard, CancelHandle, CancelSignal, CatalogWindow, Column, Connection, ConnectionOptions,
    DatabaseDriver, DatabaseList, DriverCapabilities, DriverError, EditBatchSummary,
    EditQueryTarget, EditStream, EditTarget, ErrorKind, IdleTransactionState, MeasuredPlanFormat,
    MetadataPage, ObjectDataTime, ObjectGraph, ObjectId, QueryOptions, Result, ResultCellMetadata,
    ResultCursor, SchemaObject, SessionOpener, StructureDialect, data_file_format,
};
use confined::{Confined, open_beside_confined};
use data_file::Access;
use error::{cancelled, closed, from_engine, invalid, stopped};
use ffi::Database;
use session::{Db, Session};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const MEMORY: &str = ":memory:";
const MEMORY_LIMIT: &str = "1GB";
const MAX_THREADS: usize = 4;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

pub struct DuckDbDriver {
    library: Option<PathBuf>,
}

impl DuckDbDriver {
    pub fn new(library: Option<PathBuf>) -> Self {
        Self { library }
    }
}

fn database_path(path: &Path, read_only: bool) -> Result<String> {
    let text = path
        .to_str()
        .ok_or_else(|| invalid("The DuckDB database path is not valid Unicode."))?;
    if text.is_empty() {
        return Err(invalid("Enter the path of a DuckDB database file."));
    }
    if text == MEMORY && read_only {
        return Err(invalid(
            "A DuckDB database in memory cannot be read-only. Turn off read-only access or choose a file.",
        ));
    }
    if text != MEMORY && text.contains("://") {
        return Err(invalid("Enter a local file path, not an address."));
    }
    Ok(text.to_owned())
}

struct Opened {
    session: Arc<Session>,
    access: Access,
    notices: Vec<String>,
}

fn open_engine(
    library: &Path,
    path: &str,
    access_mode: &str,
    settings: &[(&str, &str)],
) -> Result<Arc<Session>> {
    let api = library::engine(library)?;
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_THREADS)
        .to_string();
    let spill = std::env::temp_dir().join(format!("choscordb-duckdb-{}", std::process::id()));
    let spill = spill
        .to_str()
        .ok_or_else(|| invalid("The path of the temporary folder is not valid Unicode."))?;
    let database = Database::open(
        api,
        path,
        &[
            &[
                ("access_mode", access_mode),
                ("memory_limit", MEMORY_LIMIT),
                ("threads", &threads),
                ("temp_directory", spill),
                ("autoinstall_known_extensions", "false"),
            ],
            settings,
        ]
        .concat(),
    )
    .map_err(from_engine)?;
    Session::open(&Arc::new(database))
}

fn open_database(
    library: &Path,
    file: &Path,
    read_only: bool,
    settings: &[(&str, &str)],
) -> Result<Opened> {
    let Some(format) = data_file_format(file) else {
        let path = database_path(file, read_only)?;
        let access_mode = if read_only { "READ_ONLY" } else { "READ_WRITE" };
        return Ok(Opened {
            session: open_engine(library, &path, access_mode, settings)?,
            access: Access::Database,
            notices: Vec::new(),
        });
    };
    if !settings.is_empty() {
        return Err(confined::data_file_refused());
    }
    data_file::require(file)?;
    let session = open_engine(library, MEMORY, "READ_WRITE", settings)?;
    let notices = session.now(|db| data_file::show(db, file, format))?;
    Ok(Opened {
        session,
        access: Access::DataFile,
        notices,
    })
}

#[async_trait]
impl DatabaseDriver for DuckDbDriver {
    fn id(&self) -> &'static str {
        "duckdb"
    }
    fn search_dialect(&self) -> Option<&'static dyn choscordb_driver_api::SearchDialect> {
        Some(&DuckDbSearch)
    }
    fn structure_dialect(&self) -> Option<&'static dyn StructureDialect> {
        Some(&structure::DuckDbStructure)
    }
    fn measured_plan_format(&self) -> Option<MeasuredPlanFormat> {
        Some(MeasuredPlanFormat::DuckdbJson)
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            schemas: true,
            transactions: true,
            native_cancellation: true,
            server_cursors: true,
            explain_plans: true,
            editable_results: true,
            ddl: true,
            ..Default::default()
        }
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        self.open(options, None).await
    }
    async fn connect_confined(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        self.open(options, Some(Confined::new())).await
    }
}

impl DuckDbDriver {
    async fn open(
        &self,
        options: ConnectionOptions,
        confined: Option<Confined>,
    ) -> Result<Box<dyn Connection>> {
        let ConnectionOptions::Duckdb { path, read_only } = options else {
            return Err(invalid("DuckDB connection options required"));
        };
        let library = self.library.clone().ok_or_else(library::missing)?;
        let file = path.clone();
        let limits = confined.is_some();
        let opening = tokio::task::spawn_blocking(move || {
            if limits {
                open_database(&library, &file, read_only, &confined::SETTINGS)
                    .map_err(confined::in_use)
            } else {
                open_beside_confined(|| open_database(&library, &file, read_only, &[]))
            }
        });
        let opened = tokio::time::timeout(CONNECT_TIMEOUT, opening)
            .await
            .map_err(|_| DriverError::new(ErrorKind::Timeout, "DuckDB connection timed out"))?
            .map_err(|_| stopped())??;
        Ok(Box::new(DuckDbConnection {
            session: opened.session,
            next: CancelSignal::new(),
            path,
            read_only,
            access: opened.access,
            notices: opened.notices,
            confined,
        }))
    }
}

struct DuckDbConnection {
    session: Arc<Session>,
    next: Arc<CancelSignal>,
    path: PathBuf,
    read_only: bool,
    access: Access,
    notices: Vec<String>,
    confined: Option<Confined>,
}

struct SiblingSessions {
    session: std::sync::Weak<Session>,
    path: PathBuf,
    read_only: bool,
    access: Access,
}

#[async_trait]
impl SessionOpener for SiblingSessions {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        let session = self.session.upgrade().ok_or_else(closed)?;
        let sibling = session
            .call(CallGuard::NONE, |db| Session::open(db.link().database()))
            .await?;
        Ok(Box::new(DuckDbConnection {
            session: sibling,
            next: CancelSignal::new(),
            path: self.path.clone(),
            read_only: self.read_only,
            access: self.access,
            notices: Vec::new(),
            confined: None,
        }))
    }
}

impl DuckDbConnection {
    async fn quiet<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.session.call(CallGuard::NONE, job).await
    }
}

#[async_trait]
impl Connection for DuckDbConnection {
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(SiblingSessions {
            session: Arc::downgrade(&self.session),
            path: self.path.clone(),
            read_only: self.read_only,
            access: self.access,
        }))
    }
    fn notices(&self) -> Vec<String> {
        self.notices.clone()
    }
    async fn copy_database(&mut self, file: &Path) -> Result<()> {
        self.access.require_backup()?;
        let cancel = std::mem::replace(&mut self.next, CancelSignal::new());
        let guard = CallGuard {
            cancel: Some(&cancel),
            deadline: None,
        };
        let file = file.to_path_buf();
        self.session
            .call(guard, move |db| copy::copy_database(db, &file))
            .await
    }
    async fn restore_database(&mut self, file: &Path) -> Result<()> {
        self.access.require_write()?;
        if self.read_only {
            return Err(DriverError::new(
                ErrorKind::Unsupported,
                "This connection is read-only. A restore can change data.",
            ));
        }
        let cancel = std::mem::replace(&mut self.next, CancelSignal::new());
        let guard = CallGuard {
            cancel: Some(&cancel),
            deadline: None,
        };
        let file = file.to_path_buf();
        self.session
            .call(guard, move |db| restore::restore_database(db, &file))
            .await
    }
    async fn idle_transaction_state(&mut self) -> Result<Option<IdleTransactionState>> {
        self.quiet(|db| Ok(Some(db.idle()))).await
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.quiet(|db| Ok(Some(db.in_transaction()))).await
    }
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        self.next.clone()
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        options: QueryOptions,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        if max_schema_bytes < size_of::<Vec<Column>>() {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Result schema exceeds memory budget",
            ));
        }
        let cancel = std::mem::replace(&mut self.next, CancelSignal::new());
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let request = execute::Request {
            sql: sql.to_owned(),
            access: self.access,
            auto_commit: options.auto_commit,
            max_schema_bytes,
            cancel,
            deadline: options
                .timeout
                .map(|timeout| tokio::time::Instant::now() + timeout),
        };
        Ok(Box::new(execute::run(self.session.clone(), request).await?))
    }
    async fn open_object(
        &mut self,
        object: &ObjectId,
        time: &ObjectDataTime,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        time.require_current()?;
        Ok(Box::new(
            object_data::open(self.session.clone(), object.clone(), max_schema_bytes).await?,
        ))
    }
    async fn inspect_edit_target(&mut self, object: &ObjectId) -> Result<EditTarget> {
        let object = object.clone();
        self.quiet(move |db| editing::inspect_target(db, &object))
            .await
    }
    async fn inspect_edit_query(
        &mut self,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        let sql = sql.to_owned();
        self.quiet(move |db| editing::inspect_query(db, &sql, &result_columns))
            .await
    }
    async fn inspect_result_cells(
        &mut self,
        object: Option<&ObjectId>,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<Vec<ResultCellMetadata>> {
        let (object, sql) = (object.cloned(), sql.to_owned());
        self.quiet(move |db| editing::result_cells(db, object.as_ref(), &sql, result_columns))
            .await
    }
    async fn apply_edit_stream(&mut self, stream: EditStream) -> Result<EditBatchSummary> {
        self.quiet(move |db| editing::apply_stream(db, stream))
            .await
    }
    async fn list_databases(&mut self) -> Result<DatabaseList> {
        self.access.require_database()?;
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || {
            choscordb_driver_api::sibling_databases(
                &path,
                &choscordb_driver_api::DUCKDB_DATABASE_EXTENSIONS,
            )
        })
        .await
        .map_err(|_| stopped())?
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        self.quiet(move |db| catalog::load(db, parent.as_ref()))
            .await
    }
    async fn load_metadata_page(
        &mut self,
        parent: Option<ObjectId>,
        offset: u64,
        limit: u32,
    ) -> Result<MetadataPage> {
        let window = CatalogWindow::new(offset, limit)?;
        self.quiet(move |db| catalog::load_page(db, parent.as_ref(), window))
            .await
    }
    async fn load_object_graph(&mut self, object: &ObjectId) -> Result<ObjectGraph> {
        let object = object.clone();
        self.quiet(move |db| graph::load(db, &object)).await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        let object = object.clone();
        self.quiet(move |db| ddl::object_ddl(db, &object)).await
    }
    async fn commit(&mut self) -> Result<()> {
        self.quiet(|db| db.end(true)).await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.quiet(|db| db.end(false)).await
    }
    async fn close(&mut self) -> Result<()> {
        self.session.close().await
    }
}

impl Drop for DuckDbConnection {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let session = self.session.clone();
            let confined = self.confined.take();
            runtime.spawn_blocking(move || {
                let released = session.release();
                drop(confined);
                released
            });
        }
    }
}
