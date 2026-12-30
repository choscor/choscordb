mod search;
pub use search::SqlServerSearch;
mod backup;
mod catalog;
mod ddl;
mod editing;
mod error;
mod execute;
mod explain;
mod graph;
mod measure;
mod object;
mod object_data;
mod session;
mod structure;
mod value;

use async_trait::async_trait;
use choscordb_driver_api::SQL_SERVER_CERTIFICATE_FILES_UNSUPPORTED;
use choscordb_driver_api::{
    BackupScript, CancelHandle, CancelSignal, CatalogWindow, Column, Connection, ConnectionOptions,
    DatabaseDriver, DatabaseList, DriverCapabilities, DriverError, EditBatchSummary,
    EditQueryTarget, EditStream, EditTarget, ErrorKind, MAX_DATABASE_CHOICES, MeasuredPlanFormat,
    MeasuredSteps, MetadataPage, ObjectDataTime, ObjectGraph, ObjectId, QueryOptions, Result,
    ResultCellMetadata, ResultCursor, ResultSpool, Row, SchemaObject, Secret, ServerAddress,
    SessionOpener, StructureDialect, TcpRoute, TcpRouteOptions, TlsMode, ValueSpool,
    named_database_list,
};
use choscordb_tls_material::{TlsPolicy, TrustedRoots};
use editing::ROLLBACK;
use mssql_tds::{
    connection::client_context::ClientContext,
    connection_provider::tds_connection_provider::TdsConnectionProvider,
    core::{EncryptionOptions, EncryptionSetting},
};
use session::{Guard, Job, Session};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);
const SIBLING_SETTINGS: &str = "SET LOCK_TIMEOUT 10000";
const DEFAULT_DATABASE: &str = "master";

#[derive(Default)]
pub struct SqlServerDriver;

#[async_trait]
impl DatabaseDriver for SqlServerDriver {
    fn id(&self) -> &'static str {
        "sqlserver"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            schemas: true,
            transactions: true,
            native_cancellation: true,
            server_cursors: true,
            multiple_result_sets: true,
            explain_plans: true,
            editable_results: true,
            stored_procedures: true,
            database_specific_objects: false,
            ddl: true,
        }
    }
    fn search_dialect(&self) -> Option<&'static dyn choscordb_driver_api::SearchDialect> {
        Some(&SqlServerSearch)
    }
    fn structure_dialect(&self) -> Option<&'static dyn StructureDialect> {
        Some(&structure::SqlServerStructure)
    }
    fn measured_plan_format(&self) -> Option<MeasuredPlanFormat> {
        Some(MeasuredPlanFormat::DriverSteps)
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        connect(options, false).await
    }
    async fn reconnect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        connect(options, true).await
    }
}

fn encryption(tls: &TlsMode, host: &str) -> Result<EncryptionOptions> {
    let (mode, trust_server_certificate) = match tls {
        TlsMode::Disable | TlsMode::Prefer => (EncryptionSetting::PreferOff, false),
        TlsMode::Require => (EncryptionSetting::On, true),
        TlsMode::VerifyFull => (EncryptionSetting::On, false),
        TlsMode::VerifyCa => {
            return Err(DriverError::new(
                ErrorKind::Unsupported,
                "SQL Server connections cannot verify the certificate without the host name. Use full verification.",
            ));
        }
    };
    Ok(EncryptionOptions {
        mode,
        trust_server_certificate,
        host_name_in_cert: Some(host.to_owned()),
        server_certificate: None,
    })
}

struct Sessions {
    context: ClientContext,
    password: Option<Secret>,
    connect_timeout: Duration,
    tls: TlsPolicy,
    server: ServerAddress,
    route: TcpRoute,
}

impl Sessions {
    async fn open(self: &Arc<Self>) -> Result<SqlServerConnection> {
        let mut context = self.context.clone();
        context.password = self
            .password
            .as_ref()
            .map_or_else(String::new, |password| password.expose().to_owned());
        context.connect_timeout = library_timeout(self.connect_timeout);
        let source = context.data_source.clone();
        let provider = TdsConnectionProvider {};
        let client = tokio::time::timeout(
            self.connect_timeout,
            provider.create_client(context, &source, None),
        )
        .await
        .map_err(|_| self.server.timed_out())?
        .map_err(|error| {
            self.route
                .take_failure()
                .unwrap_or_else(|| error::while_connecting(error, &self.tls, &self.server))
        })?;
        Ok(SqlServerConnection {
            session: Session::new(client),
            next: CancelSignal::new(),
            sessions: self.clone(),
        })
    }
}

struct SiblingSessions(Arc<Sessions>);

#[async_trait]
impl SessionOpener for SiblingSessions {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        let connection = self.0.open().await?;
        connection
            .call(Box::new(|db| Box::pin(db.run(SIBLING_SETTINGS))))
            .await?;
        Ok(Box::new(connection))
    }
}

fn library_timeout(limit: Duration) -> u32 {
    u32::try_from(limit.as_secs()).map_or(u32::MAX, |limit| limit.saturating_mul(2))
}

fn validate_login(user: &str, database: &str) -> Result<()> {
    if user.is_empty() || user.contains('\0') {
        return Err(error::invalid("Enter a SQL Server user name"));
    }
    if database.contains('\0') {
        return Err(error::invalid("The database name is not valid"));
    }
    Ok(())
}

async fn connect(options: ConnectionOptions, fresh: bool) -> Result<Box<dyn Connection>> {
    let ConnectionOptions::SqlServer {
        proxy,
        proxy_secret,
        host,
        port,
        database,
        user,
        password,
        ssh_secret,
        ssh_jump_secrets,
        ssh_private_key,
        ssh_jump_private_keys,
        tls,
        root_certificate,
        tls_identity,
        ssh,
    } = options
    else {
        return Err(error::invalid("SQL Server connection options required"));
    };
    if root_certificate.is_some() || tls_identity.is_some() {
        return Err(DriverError::new(
            ErrorKind::Unsupported,
            SQL_SERVER_CERTIFICATE_FILES_UNSUPPORTED,
        ));
    }
    validate_login(&user, &database)?;
    let route = TcpRouteOptions {
        host,
        port,
        proxy,
        proxy_secret,
        ssh,
        ssh_secret,
        ssh_jump_secrets,
        ssh_private_key,
        ssh_jump_private_keys,
    }
    .validate()?;
    let host = route.host.clone();
    let encryption_options = encryption(&tls, &host)?;
    let connect_timeout = route.connect_timeout();
    let server = route.server_address("SQL Server");
    ServerAddress::answer_within(server.clone(), connect_timeout, async move {
        let route = route.open(fresh).await?;
        let mut context =
            ClientContext::with_data_source(&format!("tcp:{},{}", route.host, route.port));
        context.user_name = user;
        context.database = if database.is_empty() {
            DEFAULT_DATABASE.into()
        } else {
            database
        };
        context.application_name = "ChoscorDB".into();
        context.connect_retry_count = 0;
        context.encryption_options = encryption_options;
        context.login_server_name = route.forwarded().then_some(host);
        let sessions = Arc::new(Sessions {
            context,
            password,
            connect_timeout,
            tls: TlsPolicy {
                mode: tls,
                roots: TrustedRoots::SystemOnly,
            },
            server,
            route,
        });
        Ok(Box::new(sessions.open().await?) as Box<dyn Connection>)
    })
    .await
}

struct SqlServerConnection {
    session: Arc<Session>,
    next: Arc<CancelSignal>,
    sessions: Arc<Sessions>,
}

impl SqlServerConnection {
    async fn call<T: Send + 'static>(&self, job: Job<T>) -> Result<T> {
        self.session.call(Guard::none(), job).await
    }
    async fn inspect<T: Send + 'static>(&self, job: Job<T>) -> Result<T> {
        self.session.call(Guard::within(CATALOG_TIMEOUT), job).await
    }
    fn take_cancellation(&mut self) -> Result<Arc<CancelSignal>> {
        let cancel = std::mem::replace(&mut self.next, CancelSignal::new());
        if cancel.is_cancelled() {
            return Err(error::cancelled());
        }
        Ok(cancel)
    }
}

#[async_trait]
impl Connection for SqlServerConnection {
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(SiblingSessions(self.sessions.clone())))
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.call(Box::new(|db| {
            let active = db.in_transaction();
            Box::pin(async move { Ok(Some(active)) })
        }))
        .await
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
        if max_schema_bytes < std::mem::size_of::<Vec<Column>>() {
            return Err(error::schema_limit());
        }
        let cancel = self.take_cancellation()?;
        let results = ResultSpool::new(ValueSpool::new()?, error::cancelled());
        let request = execute::Request {
            sql: sql.to_owned(),
            auto_commit: options.auto_commit,
            max_schema_bytes,
            results: results.clone(),
        };
        self.session
            .start(
                Guard {
                    cancel: cancel.clone(),
                    deadline: options.timeout.map(|timeout| Instant::now() + timeout),
                    results: Some(results.clone()),
                },
                Box::new(move |db| Box::pin(execute::produce(db, request))),
            )
            .await?;
        Ok(Box::new(results.open(cancel, false).await?))
    }
    async fn open_object(
        &mut self,
        object: &ObjectId,
        time: &ObjectDataTime,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        time.require_current()?;
        let cursor =
            object_data::open(self.session.clone(), object.clone(), max_schema_bytes).await?;
        Ok(Box::new(cursor))
    }
    async fn inspect_edit_target(&mut self, object: &ObjectId) -> Result<EditTarget> {
        let object = object.clone();
        self.inspect(Box::new(move |db| {
            Box::pin(async move { editing::inspect_target(db, &object).await })
        }))
        .await
    }
    async fn inspect_edit_query(
        &mut self,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        let sql = sql.to_owned();
        self.inspect(Box::new(move |db| {
            Box::pin(async move { editing::inspect_query(db, &sql, result_columns).await })
        }))
        .await
    }
    async fn inspect_result_cells(
        &mut self,
        object: Option<&ObjectId>,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<Vec<ResultCellMetadata>> {
        let (object, sql) = (object.cloned(), sql.to_owned());
        self.inspect(Box::new(move |db| {
            Box::pin(async move {
                editing::result_cells(db, object.as_ref(), &sql, result_columns).await
            })
        }))
        .await
    }
    async fn apply_edit_stream(&mut self, stream: EditStream) -> Result<EditBatchSummary> {
        self.call(Box::new(move |db| {
            Box::pin(editing::apply_stream(db, stream))
        }))
        .await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        self.inspect(Box::new(move |db| {
            Box::pin(async move { catalog::load(db, parent.as_ref()).await })
        }))
        .await
    }
    async fn load_metadata_page(
        &mut self,
        parent: Option<ObjectId>,
        offset: u64,
        limit: u32,
    ) -> Result<MetadataPage> {
        let window = CatalogWindow::new(offset, limit)?;
        self.inspect(Box::new(move |db| {
            Box::pin(async move { catalog::load_page(db, parent.as_ref(), window).await })
        }))
        .await
    }
    async fn load_object_graph(&mut self, object: &ObjectId) -> Result<ObjectGraph> {
        let object = object.clone();
        self.inspect(Box::new(move |db| {
            Box::pin(async move { graph::load(db, &object).await })
        }))
        .await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        let object = object.clone();
        self.inspect(Box::new(move |db| {
            Box::pin(async move { ddl::object_ddl(db, &object).await })
        }))
        .await
    }
    async fn backup_script(&mut self) -> Result<BackupScript> {
        self.inspect(Box::new(|db| Box::pin(backup::load(db))))
            .await
    }
    async fn explain_plan_rows(&mut self, statement: &str) -> Result<Option<Vec<Row>>> {
        let cancel = self.take_cancellation()?;
        let statement = statement.to_owned();
        self.session
            .call(
                Guard {
                    cancel,
                    ..Guard::none()
                },
                Box::new(move |db| Box::pin(async move { explain::explain(db, &statement).await })),
            )
            .await
            .map(Some)
    }
    async fn measure_plan(&mut self, statement: &str) -> Result<Option<MeasuredSteps>> {
        let cancel = self.take_cancellation()?;
        let statement = statement.to_owned();
        self.session
            .call(
                Guard {
                    cancel,
                    ..Guard::none()
                },
                Box::new(move |db| Box::pin(async move { measure::measure(db, &statement).await })),
            )
            .await
            .map(Some)
    }
    async fn list_databases(&mut self) -> Result<DatabaseList> {
        self.inspect(Box::new(|db| {
            Box::pin(async move {
                let rows = db
                    .rows(
                        format!(
                            "SELECT TOP ({}) d.name FROM sys.databases d WHERE d.state = 0 AND HAS_DBACCESS(d.name) = 1 ORDER BY d.name",
                            MAX_DATABASE_CHOICES + 1
                        ),
                        &[],
                    )
                    .await?;
                let current = db.client.database().to_owned();
                named_database_list(rows.into_iter().flatten().flatten().collect(), current)
            })
        }))
        .await
    }
    async fn commit(&mut self) -> Result<()> {
        self.call(Box::new(|db| {
            Box::pin(db.run("WHILE @@TRANCOUNT > 0 COMMIT"))
        }))
        .await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.call(Box::new(|db| Box::pin(db.run(ROLLBACK)))).await
    }
    async fn close(&mut self) -> Result<()> {
        self.session.close().await
    }
}

impl Drop for SqlServerConnection {
    fn drop(&mut self) {
        self.session.request_stop();
    }
}
