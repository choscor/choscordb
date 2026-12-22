mod cursor;
mod ddl;
mod descriptor;
mod error;
mod explain;
mod graph;
mod metadata;
mod object;
mod session;
mod statement;
mod value;

use async_trait::async_trait;
use choscordb_driver_api::{
    CancelHandle, Connection, ConnectionOptions, DatabaseDriver, DriverCapabilities, DriverError,
    ErrorKind, MetadataPage, ObjectDataTime, ObjectGraph, ObjectId, QueryOptions, QuerySummary,
    Result, ResultCursor, Row, SchemaObject, Secret, SessionOpener, SocksRelay, SshForward,
    SshLocalForward, validate_socks_secret,
};
use cursor::{OracleCursor, Rows, Settings, Shape};
use error::{closed, from_oracle, worker_failed};
use session::{Cancellation, Guard, call};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

const FETCH_ARRAY_ROWS: u32 = 256;

#[derive(Default)]
pub struct OracleDriver;

fn capabilities() -> DriverCapabilities {
    DriverCapabilities {
        schemas: true,
        transactions: true,
        native_cancellation: true,
        server_cursors: true,
        explain_plans: true,
        stored_procedures: true,
        ddl: true,
        ..Default::default()
    }
}

#[async_trait]
impl DatabaseDriver for OracleDriver {
    fn id(&self) -> &'static str {
        "oracle"
    }
    fn capabilities(&self) -> DriverCapabilities {
        capabilities()
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        connect(options, false).await
    }
    async fn reconnect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        connect(options, true).await
    }
}

struct Sessions {
    descriptor: String,
    user: String,
    password: Option<Arc<Secret>>,
    connect_timeout: Duration,
    _tunnel: Option<Arc<SshLocalForward>>,
    _proxy: Option<Arc<SocksRelay>>,
}

impl Sessions {
    async fn open_session(self: &Arc<Self>) -> Result<OracleConnection> {
        let sessions = self.clone();
        let opening = tokio::task::spawn_blocking(move || {
            oracle::Connector::new(
                sessions.user.as_str(),
                sessions.password.as_deref().map_or("", Secret::expose),
                sessions.descriptor.as_str(),
            )
            .driver_name("ChoscorDB")
            .connect()
        });
        let conn = tokio::time::timeout(self.connect_timeout, opening)
            .await
            .map_err(|_| DriverError::new(ErrorKind::Timeout, "Oracle connection timed out"))?
            .map_err(|_| worker_failed())?
            .map_err(from_oracle)?;
        Ok(OracleConnection {
            conn: Some(Arc::new(conn)),
            closed: Arc::new(AtomicBool::new(false)),
            next: Cancellation::new(),
            sessions: self.clone(),
        })
    }
}

struct SiblingSessions(Arc<Sessions>);

#[async_trait]
impl SessionOpener for SiblingSessions {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        Ok(Box::new(self.0.open_session().await?))
    }
}

async fn connect(options: ConnectionOptions, fresh: bool) -> Result<Box<dyn Connection>> {
    let ConnectionOptions::Oracle {
        proxy,
        proxy_secret,
        host,
        port,
        service,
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
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Oracle connection options required",
        ));
    };
    if root_certificate.is_some() || tls_identity.is_some() {
        return Err(DriverError::new(
            ErrorKind::Unsupported,
            "Oracle TLS uses the trust configuration of the Oracle Client. A root certificate file or a client certificate file is unsupported.",
        ));
    }
    if user.is_empty() || user.contains('\0') {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Enter an Oracle user name",
        ));
    }
    let host = choscordb_driver_api::tcp_host(&host)?.to_owned();
    descriptor::connect_descriptor(&host, port, &service, &tls)?;
    choscordb_driver_api::OracleService::validate_tls_route(
        &tls,
        ssh.is_some() || proxy.is_some(),
    )?;
    if let Some(proxy) = &proxy {
        proxy.validate_transport(&host, port, ssh.is_some())?;
        validate_socks_secret(proxy, proxy_secret.as_ref())?;
    }
    if let Some(settings) = &ssh {
        settings.validate()?;
    }
    let connect_timeout = ssh.as_ref().map_or(Duration::from_secs(15), |settings| {
        Duration::from_secs(u64::from(settings.options.connect_timeout_seconds))
    });
    tokio::time::timeout(connect_timeout, async move {
        if fresh && let Some(settings) = &ssh {
            SshForward::invalidate_shared_context(
                settings,
                ssh_secret.as_ref(),
                &ssh_jump_secrets,
                ssh_private_key.as_ref(),
                &ssh_jump_private_keys,
                &host,
                port,
            )
            .await?;
        }
        let tunnel = match &ssh {
            Some(settings) => Some(
                SshLocalForward::open(
                    settings,
                    ssh_secret.as_ref(),
                    &ssh_jump_secrets,
                    ssh_private_key.as_ref(),
                    &ssh_jump_private_keys,
                    &host,
                    port,
                )
                .await?,
            ),
            None => None,
        };
        let relay = match proxy {
            Some(settings) => Some(
                SocksRelay::open(settings, proxy_secret, host.clone(), port, connect_timeout)
                    .await?,
            ),
            None => None,
        };
        let (target_host, target_port) = match (&tunnel, &relay) {
            (Some(tunnel), _) => {
                let address = tunnel.connect_address();
                (address.ip().to_string(), address.port())
            }
            (None, Some(relay)) => (std::net::Ipv4Addr::LOCALHOST.to_string(), relay.port()),
            (None, None) => (host.clone(), port),
        };
        let sessions = Arc::new(Sessions {
            descriptor: descriptor::connect_descriptor(&target_host, target_port, &service, &tls)?,
            user,
            password: password.map(Arc::new),
            connect_timeout,
            _tunnel: tunnel,
            _proxy: relay,
        });
        Ok(Box::new(sessions.open_session().await?) as Box<dyn Connection>)
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Timeout, "Oracle connection timed out"))?
}

struct OracleConnection {
    conn: Option<Arc<oracle::Connection>>,
    closed: Arc<AtomicBool>,
    next: Arc<Cancellation>,
    sessions: Arc<Sessions>,
}

enum Executed {
    Rows(Shape, Rows),
    Done {
        affected_rows: Option<u64>,
        warnings: Vec<String>,
    },
}

fn run(conn: &oracle::Connection, sql: &str, auto_commit: bool) -> oracle::Result<Executed> {
    let mut stmt = conn
        .statement(sql)
        .fetch_array_size(FETCH_ARRAY_ROWS)
        .build()?;
    if stmt.is_query() {
        let rows = stmt.into_result_set::<oracle::Row>(&[])?;
        let shape = Shape::of(rows.column_info());
        return Ok(Executed::Rows(shape, Box::new(rows)));
    }
    stmt.execute(&[])?;
    let affected_rows = if stmt.is_dml() {
        Some(stmt.row_count()?)
    } else {
        None
    };
    let mut warnings: Vec<String> = conn
        .last_warning()
        .map(|warning| warning.to_string())
        .into_iter()
        .collect();
    if stmt.is_plsql() && stmt.implicit_result()?.is_some() {
        warnings.push(
            "This PL/SQL block returned implicit result sets. ChoscorDB does not show Oracle implicit results.".into(),
        );
    }
    if auto_commit {
        conn.commit()?;
    }
    Ok(Executed::Done {
        affected_rows,
        warnings,
    })
}

impl OracleConnection {
    fn conn(&self) -> Result<&Arc<oracle::Connection>> {
        self.conn.as_ref().ok_or_else(closed)
    }
    async fn simple<T: Send + 'static>(
        &self,
        job: impl FnOnce(&oracle::Connection) -> oracle::Result<T> + Send + 'static,
    ) -> Result<T> {
        call(self.conn()?, Guard::NONE, job).await
    }
}

#[async_trait]
impl Connection for OracleConnection {
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(SiblingSessions(self.sessions.clone())))
    }
    fn read_only_session_sql(&self) -> Option<&'static str> {
        Some("ALTER SESSION SET READ_ONLY = TRUE")
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.simple(|conn| {
            conn.query_row_as::<Option<String>>(
                "SELECT dbms_transaction.local_transaction_id FROM dual",
                &[],
            )
        })
        .await
        .map(|id| Some(id.is_some()))
    }
    async fn ping(&mut self) -> Result<()> {
        let conn = self.conn()?.clone();
        tokio::time::timeout(
            Duration::from_secs(15),
            call(&conn, Guard::NONE, |conn| conn.ping()),
        )
        .await
        .map_err(|_| DriverError::new(ErrorKind::Timeout, "Oracle keepalive timed out"))?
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
        if max_schema_bytes < std::mem::size_of::<Vec<choscordb_driver_api::Column>>() {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Result schema exceeds memory budget",
            ));
        }
        let cancel = std::mem::replace(&mut self.next, Cancellation::new());
        if cancel.is_cancelled() {
            return Err(DriverError::new(
                ErrorKind::Cancelled,
                "Oracle query cancelled",
            ));
        }
        let conn = self.conn()?.clone();
        let text = statement::server_text(sql).to_owned();
        let auto_commit = options.auto_commit;
        let deadline = options.timeout.map(|timeout| Instant::now() + timeout);
        let executed = call(
            &conn,
            Guard {
                cancel: Some(&cancel),
                deadline,
            },
            move |conn| run(conn, &text, auto_commit),
        )
        .await?;
        let settings = Settings {
            cancel,
            deadline,
            commit_at_end: false,
            closed: self.closed.clone(),
        };
        let cursor = match executed {
            Executed::Rows(shape, rows) => {
                if shape.estimated_bytes() > max_schema_bytes {
                    call(&conn, Guard::NONE, move |_| {
                        drop(rows);
                        Ok(())
                    })
                    .await?;
                    return Err(DriverError::new(
                        ErrorKind::ResourceLimit,
                        "Result schema exceeds memory budget",
                    ));
                }
                OracleCursor::new(
                    conn,
                    Some(rows),
                    shape,
                    QuerySummary::default(),
                    Settings {
                        commit_at_end: auto_commit,
                        ..settings
                    },
                )
            }
            Executed::Done {
                affected_rows,
                warnings,
            } => OracleCursor::new(
                conn,
                None,
                Shape::empty(),
                QuerySummary {
                    affected_rows,
                    warnings,
                    ..Default::default()
                },
                settings,
            ),
        };
        Ok(Box::new(cursor))
    }
    async fn open_object(
        &mut self,
        object: &ObjectId,
        time: &ObjectDataTime,
        max_schema_bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        time.require_current()?;
        let sql = object::browse_sql(object)?;
        self.execute_bounded(&sql, QueryOptions::default(), max_schema_bytes)
            .await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        metadata::load(self.conn()?, parent.as_ref()).await
    }
    async fn load_metadata_page(
        &mut self,
        parent: Option<ObjectId>,
        offset: u64,
        limit: u32,
    ) -> Result<MetadataPage> {
        metadata::load_page(self.conn()?, parent.as_ref(), offset, limit).await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        ddl::object_ddl(self.conn()?, object).await
    }
    async fn load_object_graph(&mut self, object: &ObjectId) -> Result<ObjectGraph> {
        graph::load_object_graph(self.conn()?, object).await
    }
    async fn explain_plan_rows(&mut self, statement: &str) -> Result<Option<Vec<Row>>> {
        let cancel = std::mem::replace(&mut self.next, Cancellation::new());
        explain::explain_plan_rows(self.conn()?, &cancel, statement)
            .await
            .map(Some)
    }
    async fn commit(&mut self) -> Result<()> {
        self.simple(|conn| conn.commit()).await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.simple(|conn| conn.rollback()).await
    }
    async fn close(&mut self) -> Result<()> {
        let Some(conn) = self.conn.take() else {
            return Ok(());
        };
        self.closed.store(true, Ordering::Release);
        call(&conn, Guard::NONE, |conn| conn.rollback()).await?;
        match Arc::try_unwrap(conn) {
            Ok(conn) => tokio::task::spawn_blocking(move || conn.close())
                .await
                .map_err(|_| worker_failed())?
                .map_err(from_oracle),
            Err(_) => Ok(()),
        }
    }
}

impl Drop for OracleConnection {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        if let Some(conn) = self.conn.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn_blocking(move || drop(conn));
        }
    }
}
