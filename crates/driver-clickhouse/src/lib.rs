mod backup;
mod search;
pub use search::ClickHouseSearch;
mod catalog;
mod ddl;
mod editing;
mod error;
mod execute;
mod explain;
mod graph;
mod http;
mod measure;
mod object;
mod object_data;
mod session;
mod structure;
mod value;

use async_trait::async_trait;
use choscordb_driver_api::{
    BackupScript, CancelHandle, CancelSignal, CatalogWindow, Column, Connection, ConnectionOptions,
    DatabaseDriver, DatabaseList, DriverCapabilities, DriverError, EditBatchSummary,
    EditQueryTarget, EditStream, EditTarget, ErrorKind, MAX_DATABASE_CHOICES, MeasuredPlanFormat,
    MeasuredSteps, MetadataPage, ObjectDataTime, ObjectGraph, ObjectId, QueryOptions, Result,
    ResultCellMetadata, ResultCursor, ResultSpool, Row, SchemaObject, ServerAddress, SessionOpener,
    StructureDialect, TcpRouteOptions, TlsIdentity, TlsMode, ValueSpool, named_database_list,
};
use choscordb_tls_material::{TlsPolicy, TrustedRoots, native_connector};
use http::Endpoint;
use session::{Client, Guard, Job, Session};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tokio::time::Instant;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_USER: &str = "default";

#[derive(Default)]
pub struct ClickHouseDriver;

#[async_trait]
impl DatabaseDriver for ClickHouseDriver {
    fn id(&self) -> &'static str {
        "clickhouse"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            schemas: true,
            transactions: false,
            native_cancellation: true,
            server_cursors: false,
            multiple_result_sets: true,
            explain_plans: true,
            editable_results: false,
            stored_procedures: false,
            database_specific_objects: true,
            ddl: true,
        }
    }
    fn search_dialect(&self) -> Option<&'static dyn choscordb_driver_api::SearchDialect> {
        Some(&ClickHouseSearch)
    }
    fn structure_dialect(&self) -> Option<&'static dyn StructureDialect> {
        Some(&structure::ClickHouseStructure)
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

async fn connect(options: ConnectionOptions, fresh: bool) -> Result<Box<dyn Connection>> {
    let ConnectionOptions::ClickHouse {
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
        return Err(error::invalid("ClickHouse connection options required"));
    };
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
    let connect_timeout = route.connect_timeout();
    let server = route.server_address("ClickHouse");
    let (policy, tls) = encryption(tls, root_certificate, tls_identity).await?;
    ServerAddress::answer_within(server.clone(), connect_timeout, async move {
        let mut endpoint = Endpoint {
            route: route.open(fresh).await?,
            host,
            port,
            user: Some(user)
                .filter(|user| !user.is_empty())
                .unwrap_or_else(|| DEFAULT_USER.into()),
            password,
            tls,
            policy,
            connect_timeout,
            server: server.clone(),
            answered: AtomicBool::new(false),
        };
        endpoint.choose_transport().await?;
        let connection =
            ClickHouseConnection::open(Arc::new(endpoint), Arc::from(database)).await?;
        Ok(Box::new(connection) as Box<dyn Connection>)
    })
    .await
}

async fn encryption(
    mode: TlsMode,
    root_certificate: Option<PathBuf>,
    identity: Option<TlsIdentity>,
) -> Result<(TlsPolicy, Option<tokio_native_tls::TlsConnector>)> {
    let policy = TlsPolicy {
        mode: mode.clone(),
        roots: TrustedRoots::for_file(root_certificate.as_ref()),
    };
    if mode == TlsMode::Disable {
        return Ok((policy, None));
    }
    let connector = native_connector(mode, root_certificate, identity).await?;
    Ok((policy, Some(connector.into())))
}

struct SiblingSessions {
    endpoint: Arc<Endpoint>,
    database: Arc<str>,
}

#[async_trait]
impl SessionOpener for SiblingSessions {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        let connection =
            ClickHouseConnection::open(self.endpoint.clone(), self.database.clone()).await?;
        Ok(Box::new(connection))
    }
}

struct ClickHouseConnection {
    session: Arc<Session>,
    catalog: Arc<Session>,
    next: Arc<CancelSignal>,
    endpoint: Arc<Endpoint>,
    database: Arc<str>,
}

fn while_connecting(mut error: DriverError) -> DriverError {
    if error.kind == ErrorKind::Disconnected || error::has_code(&error, error::UNKNOWN_DATABASE) {
        error.kind = ErrorKind::Connection;
    }
    error
}

impl ClickHouseConnection {
    async fn open(endpoint: Arc<Endpoint>, database: Arc<str>) -> Result<Self> {
        let mut client = Client::with_session(endpoint.clone(), &database);
        client.run("SELECT 1").await.map_err(while_connecting)?;
        Ok(Self {
            session: Session::new(client),
            catalog: Session::new(Client::detached(endpoint.clone())),
            next: CancelSignal::new(),
            endpoint,
            database,
        })
    }
    async fn inspect<T: Send + 'static>(&self, job: Job<T>) -> Result<T> {
        self.catalog.call(Guard::within(CATALOG_TIMEOUT), job).await
    }
    async fn inspect_in_session<T: Send + 'static>(&self, job: Job<T>) -> Result<T> {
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
impl Connection for ClickHouseConnection {
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(SiblingSessions {
            endpoint: self.endpoint.clone(),
            database: self.database.clone(),
        }))
    }
    fn read_only_session_sql(&self) -> Option<&'static str> {
        Some("SET readonly = 2")
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.session.ensure_open().await?;
        Ok(Some(false))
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
        if !options.auto_commit {
            return Err(error::no_transactions());
        }
        let cancel = self.take_cancellation()?;
        let results = ResultSpool::new(ValueSpool::new()?, error::cancelled());
        let request = execute::Request {
            sql: sql.to_owned(),
            max_schema_bytes,
            results: results.clone(),
        };
        let guard = Guard {
            cancel: cancel.clone(),
            deadline: options.timeout.map(|timeout| Instant::now() + timeout),
            results: Some(results.clone()),
        };
        self.session
            .start(
                guard,
                Box::new(move |client| Box::pin(execute::produce(client, request))),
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
            object_data::open(self.catalog.clone(), object.clone(), max_schema_bytes).await?;
        Ok(Box::new(cursor))
    }
    async fn inspect_edit_target(&mut self, object: &ObjectId) -> Result<EditTarget> {
        let object = object.clone();
        self.inspect(Box::new(move |client| {
            Box::pin(async move { editing::inspect_target(client, &object).await })
        }))
        .await
    }
    async fn inspect_edit_query(
        &mut self,
        sql: &str,
        result_columns: Vec<String>,
    ) -> Result<EditQueryTarget> {
        let sql = sql.to_owned();
        self.inspect_in_session(Box::new(move |client| {
            Box::pin(async move { editing::inspect_query(client, &sql, result_columns).await })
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
        self.inspect_in_session(Box::new(move |client| {
            Box::pin(async move {
                editing::result_cells(client, object.as_ref(), &sql, result_columns).await
            })
        }))
        .await
    }
    async fn apply_edit_stream(&mut self, stream: EditStream) -> Result<EditBatchSummary> {
        self.session
            .call(
                Guard::none(),
                Box::new(move |client| Box::pin(editing::apply_stream(client, stream))),
            )
            .await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        self.inspect(Box::new(move |client| {
            Box::pin(async move { catalog::load(client, parent.as_ref()).await })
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
        self.inspect(Box::new(move |client| {
            Box::pin(async move { catalog::load_page(client, parent.as_ref(), window).await })
        }))
        .await
    }
    async fn load_object_graph(&mut self, object: &ObjectId) -> Result<ObjectGraph> {
        let object = object.clone();
        self.inspect(Box::new(move |client| {
            Box::pin(async move { graph::load(client, &object).await })
        }))
        .await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        let object = object.clone();
        self.inspect(Box::new(move |client| {
            Box::pin(async move { ddl::object_ddl(client, &object).await })
        }))
        .await
    }
    async fn backup_script(&mut self) -> Result<BackupScript> {
        let cancel = self.take_cancellation()?;
        let job: Job<BackupScript> = Box::new(|client| Box::pin(backup::load(client)));
        self.session.call(Guard::cancelled_by(cancel), job).await
    }
    async fn explain_plan_rows(&mut self, statement: &str) -> Result<Option<Vec<Row>>> {
        let cancel = self.take_cancellation()?;
        let statement = statement.to_owned();
        self.session
            .call(
                Guard::cancelled_by(cancel),
                Box::new(move |client| {
                    Box::pin(async move { explain::explain(client, &statement).await })
                }),
            )
            .await
            .map(Some)
    }
    async fn measure_plan(&mut self, statement: &str) -> Result<Option<MeasuredSteps>> {
        let cancel = self.take_cancellation()?;
        let statement = statement.to_owned();
        self.session
            .call(
                Guard::cancelled_by(cancel),
                Box::new(move |client| {
                    Box::pin(async move { measure::measure(client, &statement).await })
                }),
            )
            .await
            .map(Some)
    }
    async fn list_databases(&mut self) -> Result<DatabaseList> {
        self.inspect_in_session(Box::new(|client| {
            Box::pin(async move {
                let rows = client
                    .rows(format!(
                        "SELECT name, currentDatabase() FROM system.databases ORDER BY name LIMIT {}",
                        MAX_DATABASE_CHOICES + 1
                    ))
                    .await?;
                let mut current = String::new();
                let mut names = Vec::with_capacity(rows.len());
                for row in rows {
                    let mut values = row.into_iter();
                    names.push(catalog::required(values.next())?);
                    current = catalog::required(values.next())?;
                }
                named_database_list(names, current)
            })
        }))
        .await
    }
    async fn commit(&mut self) -> Result<()> {
        Err(error::no_transactions())
    }
    async fn rollback(&mut self) -> Result<()> {
        Err(error::no_transactions())
    }
    async fn close(&mut self) -> Result<()> {
        self.session.close().await;
        self.catalog.close().await;
        Ok(())
    }
}

impl Drop for ClickHouseConnection {
    fn drop(&mut self) {
        self.session.request_stop();
        self.catalog.request_stop();
    }
}
