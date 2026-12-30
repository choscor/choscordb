mod search;
pub use search::PostgresSearch;
mod structure;
pub use structure::PostgresStructure;
mod graph;
mod idle_transaction;
mod metadata;
mod object_data;
mod row_field;
mod ssh;
mod tls;
mod tls_response;
mod transaction_control;
mod type_name;
mod worker;
use async_trait::async_trait;
use choscordb_driver_api::*;
use choscordb_tls_material::{TlsPolicy, TrustedRoots};
use futures_util::StreamExt;
use postgres_native_tls::MakeTlsConnector;
use socket2::{SockRef, TcpKeepalive};
use std::future::Future;
use std::sync::{Arc, Mutex};
use tls_response::TlsResponseGuard;
use tokio::sync::{mpsc, oneshot};
use tokio_postgres::tls::MakeTlsConnect;
fn tcp_keepalive(config: &tokio_postgres::Config) -> Option<TcpKeepalive> {
    if !config.get_keepalives() {
        return None;
    }
    let mut keepalive = TcpKeepalive::new().with_time(config.get_keepalives_idle());
    #[cfg(not(any(
        target_os = "aix",
        target_os = "redox",
        target_os = "solaris",
        target_os = "openbsd"
    )))]
    if let Some(interval) = config.get_keepalives_interval() {
        keepalive = keepalive.with_interval(interval);
    }
    #[cfg(not(any(
        target_os = "aix",
        target_os = "redox",
        target_os = "solaris",
        target_os = "windows",
        target_os = "openbsd"
    )))]
    if let Some(retries) = config.get_keepalives_retries() {
        keepalive = keepalive.with_retries(retries);
    }
    Some(keepalive)
}
fn configure_tcp(
    stream: &tokio::net::TcpStream,
    keepalive: Option<&TcpKeepalive>,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    match keepalive {
        Some(keepalive) => SockRef::from(stream).set_tcp_keepalive(keepalive),
        None => Ok(()),
    }
}
async fn direct_stream(endpoint: &Endpoint) -> std::io::Result<tokio::net::TcpStream> {
    let stream = tokio::net::TcpStream::connect((endpoint.host.as_str(), endpoint.port)).await?;
    configure_tcp(&stream, endpoint.tcp_keepalive.as_ref())?;
    Ok(stream)
}
fn cancellation_failure(_: std::io::Error) -> DriverError {
    DriverError::new(
        ErrorKind::Connection,
        "PostgreSQL cancellation TCP connection failed",
    )
}
fn display_notice(code: &str, message: &str) -> String {
    const MAX_BYTES: usize = 512;
    let mut output = String::with_capacity(MAX_BYTES);
    output.push('[');
    output.push_str(code);
    output.push_str("] ");
    let remaining = MAX_BYTES.saturating_sub(output.len());
    if message.len() <= remaining {
        output.push_str(message);
    } else {
        let mut end = remaining.saturating_sub('…'.len_utf8());
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        output.push_str(&message[..end]);
        output.push('…');
    }
    output
}
pub struct PostgresDriver;
type Reply<T> = oneshot::Sender<Result<T>>;
struct Started {
    summary: QuerySummary,
    id: u32,
    columns: Vec<Column>,
    reader: Arc<dyn DeferredReader>,
}
struct Fetched {
    page: ResultPage,
    summary: QuerySummary,
}
const COCKROACHDB_PARAMETER: &str = "crdb_version";
enum Command {
    ObjectOpen(ObjectId, usize, Reply<object_data::Opened>),
    ObjectRead(object_data::Read, Reply<Fetched>),
    Execute(String, QueryOptions, usize, Reply<Started>),
    Fetch(u32, PageSize, usize, Reply<Fetched>),
    Finish(u32, Reply<()>),
    Metadata(Option<ObjectId>, Reply<Vec<SchemaObject>>),
    Graph(ObjectId, Reply<ObjectGraph>),
    Ddl(ObjectId, Reply<String>),
    Databases(Reply<choscordb_driver_api::DatabaseList>),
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
    BeginTransaction(TransactionCharacteristics, Reply<()>),
    ChainTransaction(bool, Reply<()>),
    TransactionState(Reply<Option<bool>>),
    IdleTransactionState(Reply<Option<IdleTransactionState>>),
    Close(Reply<()>),
}
impl Command {
    fn reads_the_catalog(&self) -> bool {
        matches!(
            self,
            Command::ObjectOpen(..)
                | Command::ObjectRead(..)
                | Command::Metadata(..)
                | Command::Graph(..)
                | Command::Ddl(..)
                | Command::Databases(..)
                | Command::EditTarget(..)
                | Command::EditQuery(..)
                | Command::ResultCells(..)
        )
    }
    fn refuse(self, error: DriverError) {
        match self {
            Command::ObjectOpen(_, _, reply) => send_reply(reply, Err(error)),
            Command::Execute(_, _, _, reply) => send_reply(reply, Err(error)),
            Command::ObjectRead(_, reply) | Command::Fetch(_, _, _, reply) => {
                send_reply(reply, Err(error));
            }
            Command::Metadata(_, reply) => send_reply(reply, Err(error)),
            Command::Graph(_, reply) => send_reply(reply, Err(error)),
            Command::Ddl(_, reply) => send_reply(reply, Err(error)),
            Command::Databases(reply) => send_reply(reply, Err(error)),
            Command::Edit(_, reply) => send_reply(reply, Err(error)),
            Command::EditTarget(_, reply) => send_reply(reply, Err(error)),
            Command::EditQuery(_, _, reply) => send_reply(reply, Err(error)),
            Command::ResultCells(_, _, _, reply) => send_reply(reply, Err(error)),
            Command::TransactionState(reply) => send_reply(reply, Err(error)),
            Command::IdleTransactionState(reply) => send_reply(reply, Err(error)),
            Command::Finish(_, reply)
            | Command::Transaction(_, reply)
            | Command::BeginTransaction(_, reply)
            | Command::ChainTransaction(_, reply)
            | Command::Close(reply) => send_reply(reply, Err(error)),
        }
    }
}
fn disconnected() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "PostgreSQL connection is closed")
}
fn ends_session(error: &tokio_postgres::error::DbError) -> bool {
    use tokio_postgres::error::Severity;
    match error.parsed_severity() {
        Some(severity) => matches!(severity, Severity::Fatal | Severity::Panic),
        None => {
            matches!(error.severity(), "FATAL" | "PANIC")
                || matches!(error.code().code(), "57P01" | "57P02" | "57P04")
        }
    }
}
pub(crate) fn normalize(error: tokio_postgres::Error) -> DriverError {
    if let Some(db) = error.as_db_error() {
        let code = db.code().code();
        let kind = if code == "57014" {
            ErrorKind::Cancelled
        } else if code.starts_with("28") {
            ErrorKind::Authentication
        } else if ends_session(db) {
            ErrorKind::Disconnected
        } else {
            ErrorKind::Query
        };
        DriverError::new(kind, db.message()).with_code(code)
    } else if error.is_closed() {
        disconnected()
    } else {
        DriverError::new(ErrorKind::Connection, "PostgreSQL communication failed")
    }
}
#[derive(Clone)]
struct Client(mpsc::Sender<Command>);
impl Client {
    async fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Command) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.0.try_send(make(tx)).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => {
                DriverError::new(ErrorKind::ResourceLimit, "PostgreSQL command queue is full")
            }
            _ => disconnected(),
        })?;
        rx.await.map_err(|_| disconnected())?
    }
}
#[derive(Default)]
struct Generation {
    current: u64,
    cancelled: Option<u64>,
    running: bool,
}
#[derive(Default)]
struct Closing {
    requested: std::sync::atomic::AtomicBool,
    changed: tokio::sync::Notify,
}
impl Closing {
    fn is_requested(&self) -> bool {
        self.requested.load(std::sync::atomic::Ordering::Acquire)
    }
    fn request(&self) {
        self.requested
            .store(true, std::sync::atomic::Ordering::Release);
        self.changed.notify_waiters();
    }
    async fn auxiliary<T>(
        &self,
        pump: &tokio::task::JoinHandle<()>,
        operation: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        let changed = self.changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        let stopped = async {
            if !self.is_requested() {
                changed.await;
            }
        };
        tokio::select! {
            biased;
            _ = stopped => {
                pump.abort();
                Err(DriverError::new(ErrorKind::Disconnected, "Connection closed during database operation"))
            }
            result = operation => result,
        }
    }
}
struct Endpoint {
    server: ServerAddress,
    config: tokio_postgres::Config,
    tls_policy: TlsPolicy,
    tls: MakeTlsConnector,
    proxy: Option<SocksProxy>,
    proxy_secret: Option<Secret>,
    ssh: Option<SshTunnel>,
    ssh_secret: Option<Secret>,
    ssh_jump_secrets: std::collections::BTreeMap<String, Secret>,
    ssh_private_key: Option<Secret>,
    ssh_jump_private_keys: std::collections::BTreeMap<String, Secret>,
    host: String,
    port: u16,
    connect_timeout: std::time::Duration,
    prefer_tls: bool,
    tcp_keepalive: Option<TcpKeepalive>,
}
struct CancelSignal {
    closing: Closing,
    state: tokio::sync::Mutex<Generation>,
    stopped: tokio::sync::Notify,
    next: std::sync::atomic::AtomicU64,
    token: tokio_postgres::CancelToken,
    endpoint: Arc<Endpoint>,
    exclusive_portal: bool,
}
impl CancelSignal {
    fn new(
        token: tokio_postgres::CancelToken,
        endpoint: Arc<Endpoint>,
        exclusive_portal: bool,
    ) -> Self {
        Self {
            closing: Closing::default(),
            state: tokio::sync::Mutex::new(Generation::default()),
            stopped: tokio::sync::Notify::new(),
            next: std::sync::atomic::AtomicU64::new(1),
            token,
            endpoint,
            exclusive_portal,
        }
    }
    async fn send_cancel(&self) -> Result<()> {
        if let Some(settings) = &self.endpoint.ssh {
            tokio::time::timeout(self.endpoint.connect_timeout, async {
                let mut stream = ssh::Stream::open_channel_with_keys(
                    settings,
                    self.endpoint.ssh_secret.as_ref(),
                    &self.endpoint.ssh_jump_secrets,
                    self.endpoint.ssh_private_key.as_ref(),
                    &self.endpoint.ssh_jump_private_keys,
                    &self.endpoint.host,
                    self.endpoint.port,
                )
                .await?;
                let tls = <MakeTlsConnector as MakeTlsConnect<TlsResponseGuard<ssh::Stream>>>::make_tls_connect(
                    &mut self.endpoint.tls.clone(),
                    &self.endpoint.host,
                )
                .map_err(|_| DriverError::new(ErrorKind::Tls, "Cannot initialize TLS"))?;
                let mut process = stream.take_process();
                self.token
                    .cancel_query_raw(TlsResponseGuard::new(stream, self.endpoint.prefer_tls), tls)
                    .await
                    .map_err(normalize)?;
                process.finish().await
            })
            .await
            .map_err(|_| ssh::timeout_error())?
        } else if let Some(proxy) = &self.endpoint.proxy {
            tokio::time::timeout(self.endpoint.connect_timeout, async {
                let stream = connect_socks(
                    proxy,
                    self.endpoint.proxy_secret.as_ref(),
                    &self.endpoint.host,
                    self.endpoint.port,
                    self.endpoint.connect_timeout,
                )
                .await?;
                let tls = <MakeTlsConnector as MakeTlsConnect<
                    TlsResponseGuard<tokio::net::TcpStream>,
                >>::make_tls_connect(
                    &mut self.endpoint.tls.clone(), &self.endpoint.host
                )
                .map_err(|_| DriverError::new(ErrorKind::Tls, "Cannot initialize TLS"))?;
                self.token
                    .cancel_query_raw(TlsResponseGuard::new(stream, self.endpoint.prefer_tls), tls)
                    .await
                    .map_err(normalize)
            })
            .await
            .map_err(|_| {
                DriverError::new(
                    ErrorKind::Timeout,
                    "PostgreSQL proxy cancellation timed out",
                )
            })?
        } else if self.endpoint.prefer_tls {
            tokio::time::timeout(self.endpoint.connect_timeout, async {
                let stream = direct_stream(&self.endpoint)
                    .await
                    .map_err(cancellation_failure)?;
                let tls = <MakeTlsConnector as MakeTlsConnect<
                    TlsResponseGuard<tokio::net::TcpStream>,
                >>::make_tls_connect(
                    &mut self.endpoint.tls.clone(), &self.endpoint.host
                )
                .map_err(|_| DriverError::new(ErrorKind::Tls, "Cannot initialize TLS"))?;
                self.token
                    .cancel_query_raw(TlsResponseGuard::new(stream, true), tls)
                    .await
                    .map_err(normalize)
            })
            .await
            .map_err(|_| {
                DriverError::new(ErrorKind::Timeout, "PostgreSQL cancellation timed out")
            })?
        } else {
            tokio::time::timeout(
                self.endpoint.connect_timeout,
                self.token.cancel_query(self.endpoint.tls.clone()),
            )
            .await
            .map_err(|_| DriverError::new(ErrorKind::Timeout, "PostgreSQL cancellation timed out"))?
            .map_err(normalize)
        }
    }
    async fn until_stopped<F: Future<Output = Result<bool>>>(
        &self,
        interrupt: impl Fn() -> F,
    ) -> Result<()> {
        let mut repeat = CancelRepeat::default();
        loop {
            let stopped = self.stopped.notified();
            tokio::pin!(stopped);
            stopped.as_mut().enable();
            if !interrupt().await? || self.closing.is_requested() {
                return Ok(());
            }
            repeat.wait(stopped).await;
        }
    }
    async fn interrupt_current(&self) -> Result<()> {
        self.closing.request();
        let mut state = self.state.lock().await;
        state.cancelled = Some(state.current);
        if state.running {
            self.send_cancel().await?;
        }
        Ok(())
    }
}
struct QueryCancellation {
    shared: Arc<CancelSignal>,
    generation: u64,
}
impl QueryCancellation {
    async fn interrupt(&self) -> Result<bool> {
        let mut state = self.shared.state.lock().await;
        if state.current == self.generation {
            state.cancelled = Some(self.generation);
            if state.running {
                self.shared.send_cancel().await?;
                return Ok(true);
            }
        } else if state.current.checked_add(1) == Some(self.generation) {
            state.cancelled = Some(self.generation);
        }
        Ok(false)
    }
}
#[async_trait]
impl CancelHandle for QueryCancellation {
    async fn cancel(&self) -> Result<()> {
        self.shared.until_stopped(|| self.interrupt()).await
    }
}
struct PostgresConnection {
    client: Client,
    cancel: Arc<CancelSignal>,
}
struct Cursor {
    client: Client,
    id: u32,
    columns: Vec<Column>,
    reader: Arc<dyn DeferredReader>,
    summary: QuerySummary,
}
#[async_trait]
impl DatabaseDriver for PostgresDriver {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn search_dialect(&self) -> Option<&'static dyn choscordb_driver_api::SearchDialect> {
        Some(&PostgresSearch)
    }
    fn structure_dialect(&self) -> Option<&'static dyn StructureDialect> {
        Some(&PostgresStructure)
    }
    fn measured_plan_format(&self) -> Option<MeasuredPlanFormat> {
        Some(MeasuredPlanFormat::PostgresJson)
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            schemas: true,
            transactions: true,
            native_cancellation: true,
            server_cursors: true,
            explain_plans: true,
            ddl: true,
            ..Default::default()
        }
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        self.connect_native(options, false).await
    }
    async fn reconnect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        self.connect_native(options, true).await
    }
}
impl PostgresDriver {
    async fn connect_native(
        &self,
        options: ConnectionOptions,
        fresh: bool,
    ) -> Result<Box<dyn Connection>> {
        let ConnectionOptions::Postgres {
            proxy,
            proxy_secret,
            host,
            port,
            database,
            user,
            password,
            ssh_secret,
            tls,
            root_certificate,
            tls_identity,
            ssh,
            ssh_jump_secrets,
            ssh_private_key,
            ssh_jump_private_keys,
        } = options
        else {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "PostgreSQL options required",
            ));
        };
        let unix_socket = host.starts_with('/');
        if unix_socket
            && (!cfg!(unix) || !matches!(tls, TlsMode::Disable | TlsMode::Prefer) || ssh.is_some())
        {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "Unix sockets require a local connection without required TLS",
            ));
        }
        let tls = if unix_socket && tls == TlsMode::Prefer {
            TlsMode::Disable
        } else {
            tls
        };
        let host = if unix_socket {
            host
        } else {
            choscordb_driver_api::tcp_host(&host)?.to_owned()
        };
        if host.is_empty()
            || host.contains('\0')
            || port == 0
            || user.is_empty()
            || user.contains('\0')
            || database.contains('\0')
        {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "Invalid PostgreSQL connection options",
            ));
        }
        if let Some(settings) = &ssh {
            settings.validate()?;
        }
        if let Some(proxy) = &proxy {
            proxy.validate_transport(&host, port, ssh.is_some())?;
            validate_socks_secret(proxy, proxy_secret.as_ref())?;
        }
        let connect_timeout = SshTunnel::connect_timeout(ssh.as_ref());
        let server = ServerAddress::routed("PostgreSQL", &host, port, ssh.as_ref(), proxy.as_ref());
        ServerAddress::answer_within(server.clone(), connect_timeout, async move {
            let tls_mode_is_prefer = tls == TlsMode::Prefer;
            let tls_policy = TlsPolicy {
                mode: tls.clone(),
                roots: TrustedRoots::for_file(root_certificate.as_ref()),
            };
            let connector = tls::connector(tls.clone(), root_certificate, tls_identity).await?;
            let mut config = tokio_postgres::Config::new();
            config
                .host(&host)
                .port(port)
                .dbname(if database.is_empty() {
                    &user
                } else {
                    &database
                })
                .user(&user)
                .application_name("ChoscorDB")
                .connect_timeout(connect_timeout)
                .ssl_mode(match tls {
                    TlsMode::Disable => tokio_postgres::config::SslMode::Disable,
                    TlsMode::Prefer => tokio_postgres::config::SslMode::Prefer,
                    _ => tokio_postgres::config::SslMode::Require,
                });
            if let Some(password) = password {
                config.password(password.expose());
            }
            let endpoint = Arc::new(Endpoint {
                server,
                tcp_keepalive: tcp_keepalive(&config),
                config,
                tls_policy,
                tls: connector,
                proxy,
                proxy_secret,
                ssh,
                ssh_secret,
                ssh_jump_secrets,
                ssh_private_key,
                ssh_jump_private_keys,
                host,
                port,
                connect_timeout,
                prefer_tls: tls_mode_is_prefer,
            });
            if fresh && let Some(settings) = &endpoint.ssh {
                SshForward::invalidate_shared_context(
                    settings,
                    endpoint.ssh_secret.as_ref(),
                    &endpoint.ssh_jump_secrets,
                    endpoint.ssh_private_key.as_ref(),
                    &endpoint.ssh_jump_private_keys,
                    &endpoint.host,
                    endpoint.port,
                )
                .await?;
            }
            Ok(Box::new(open_session(endpoint).await?) as Box<dyn Connection>)
        })
        .await
    }
}
const PASSWORD_MISSING: &str = "password missing";
fn inspect<S, T>(
    mut connection: tokio_postgres::Connection<S, T>,
) -> (
    bool,
    futures_util::stream::BoxStream<
        'static,
        std::result::Result<tokio_postgres::AsyncMessage, tokio_postgres::Error>,
    >,
)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    (
        connection.parameter(COCKROACHDB_PARAMETER).is_some(),
        futures_util::stream::poll_fn(move |cx| connection.poll_message(cx)).boxed(),
    )
}
fn wants_password(error: &tokio_postgres::Error) -> bool {
    std::error::Error::source(error).is_some_and(|cause| cause.to_string() == PASSWORD_MISSING)
}
fn connection_error(endpoint: &Endpoint, error: tokio_postgres::Error) -> DriverError {
    if error.as_db_error().is_some() {
        let mut error = normalize(error);
        if error.kind != ErrorKind::Authentication {
            error.kind = ErrorKind::Connection;
        }
        error
    } else if let Some(failure) = tls::failure(&endpoint.tls_policy, &error) {
        failure
    } else if wants_password(&error) {
        endpoint.server.password_missing()
    } else {
        endpoint.server.connection_failure(&error)
    }
}
async fn open_session(endpoint: Arc<Endpoint>) -> Result<PostgresConnection> {
    let e = &*endpoint;
    let connection_error = |error| connection_error(e, error);
    let (client, (exclusive_portal, mut messages)) = if let Some(settings) = &e.ssh {
        let stream = ssh::Stream::open_with_keys(
            settings,
            e.ssh_secret.as_ref(),
            &e.ssh_jump_secrets,
            e.ssh_private_key.as_ref(),
            &e.ssh_jump_private_keys,
            &e.host,
            e.port,
        )
        .await?;
        let tls =
            <MakeTlsConnector as MakeTlsConnect<TlsResponseGuard<ssh::Stream>>>::make_tls_connect(
                &mut e.tls.clone(),
                &e.host,
            )
            .map_err(|_| DriverError::new(ErrorKind::Tls, "Cannot initialize TLS"))?;
        let (client, connection) = tokio::time::timeout(
            std::time::Duration::from_secs(u64::from(settings.options.connect_timeout_seconds)),
            e.config
                .connect_raw(TlsResponseGuard::new(stream, e.prefer_tls), tls),
        )
        .await
        .map_err(|_| ssh::timeout_error())?
        .map_err(connection_error)?;
        (client, inspect(connection))
    } else if let Some(proxy) = &e.proxy {
        let stream = connect_socks(
            proxy,
            e.proxy_secret.as_ref(),
            &e.host,
            e.port,
            e.connect_timeout,
        )
        .await?;
        let tls=<MakeTlsConnector as MakeTlsConnect<TlsResponseGuard<tokio::net::TcpStream>>>::make_tls_connect(&mut e.tls.clone(),&e.host).map_err(|_|DriverError::new(ErrorKind::Tls,"Cannot initialize TLS"))?;
        let (client, connection) = e
            .config
            .connect_raw(TlsResponseGuard::new(stream, e.prefer_tls), tls)
            .await
            .map_err(connection_error)?;
        (client, inspect(connection))
    } else if e.prefer_tls {
        let stream = direct_stream(e)
            .await
            .map_err(|error| e.server.connection_failure(&error))?;
        let tls=<MakeTlsConnector as MakeTlsConnect<TlsResponseGuard<tokio::net::TcpStream>>>::make_tls_connect(&mut e.tls.clone(),&e.host).map_err(|_|DriverError::new(ErrorKind::Tls,"Cannot initialize TLS"))?;
        let (client, connection) = e
            .config
            .connect_raw(TlsResponseGuard::new(stream, true), tls)
            .await
            .map_err(connection_error)?;
        (client, inspect(connection))
    } else {
        let (client, connection) = e
            .config
            .connect(e.tls.clone())
            .await
            .map_err(connection_error)?;
        (client, inspect(connection))
    };
    let notices = Arc::new(Mutex::new(Vec::new()));
    let incoming = notices.clone();
    let pump = tokio::spawn(async move {
        while let Some(message) = messages.next().await {
            match message {
                Ok(tokio_postgres::AsyncMessage::Notice(notice)) => {
                    if let Ok(mut list) = incoming.lock()
                        && list.len() < 16
                    {
                        list.push(display_notice(notice.code().code(), notice.message()));
                    }
                }
                Err(_) => break,
                _ => {}
            }
        }
    });
    let cancel = Arc::new(CancelSignal::new(
        client.cancel_token(),
        endpoint.clone(),
        exclusive_portal,
    ));
    let (tx, rx) = mpsc::channel(32);
    tokio::spawn(worker::run(client, rx, cancel.clone(), notices, pump));
    let connection = PostgresConnection {
        client: Client(tx),
        cancel,
    };
    Ok(connection)
}
struct Sessions(Arc<Endpoint>);
#[async_trait]
impl SessionOpener for Sessions {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        let session = tokio::time::timeout(self.0.connect_timeout, open_session(self.0.clone()))
            .await
            .map_err(|_| {
                DriverError::new(ErrorKind::Timeout, "PostgreSQL connection timed out")
            })??;
        Ok(Box::new(session))
    }
}
#[async_trait]
impl Connection for PostgresConnection {
    fn read_only_session_sql(&self) -> Option<&'static str> {
        Some("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY")
    }
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(Sessions(self.cancel.endpoint.clone())))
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
    async fn idle_transaction_state(&mut self) -> Result<Option<IdleTransactionState>> {
        self.client.request(Command::IdleTransactionState).await
    }
    async fn begin_transaction(
        &mut self,
        characteristics: TransactionCharacteristics,
    ) -> Result<()> {
        self.client
            .request(|reply| Command::BeginTransaction(characteristics, reply))
            .await
    }
    async fn chain_transaction(&mut self, commit: bool) -> Result<()> {
        self.client
            .request(|reply| Command::ChainTransaction(commit, reply))
            .await
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        self.client.request(Command::TransactionState).await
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
            generation: self.cancel.next.load(std::sync::atomic::Ordering::Acquire),
        })
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        options: QueryOptions,
        max: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        if max < std::mem::size_of::<Vec<Column>>() {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Result schema exceeds memory budget",
            ));
        }
        if let Some(cursor) = transaction_control::execute(self, sql, &options, max).await? {
            return Ok(cursor);
        }
        let start = self
            .client
            .request(|r| Command::Execute(sql.into(), options, max, r))
            .await?;
        Ok(Box::new(Cursor {
            client: self.client.clone(),
            id: start.id,
            columns: start.columns,
            reader: start.reader,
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
        object_data::open(self.client.clone(), self.cancel.clone(), object, max).await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        self.client.request(|r| Command::Metadata(parent, r)).await
    }
    async fn load_object_graph(&mut self, object: &ObjectId) -> Result<ObjectGraph> {
        self.client
            .request(|r| Command::Graph(object.clone(), r))
            .await
    }
    async fn object_ddl(&mut self, object: &ObjectId) -> Result<String> {
        self.client
            .request(|r| Command::Ddl(object.clone(), r))
            .await
    }
    async fn list_databases(&mut self) -> Result<choscordb_driver_api::DatabaseList> {
        self.client.request(Command::Databases).await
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
        self.cancel.interrupt_current().await?;
        self.client.request(Command::Close).await
    }
}
impl Drop for PostgresConnection {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let cancel = self.cancel.clone();
            runtime.spawn(async move {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "drop cannot report; the close command below ends the session"
                )]
                let _ = cancel.interrupt_current().await;
            });
        }
        let (tx, _) = oneshot::channel();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "drop cannot report; the worker also stops when the last sender drops"
        )]
        let _ = self.client.0.try_send(Command::Close(tx));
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
    async fn fetch_page_bounded(&mut self, size: PageSize, max: usize) -> Result<ResultPage> {
        if max < std::mem::size_of::<ResultPage>() {
            return Err(DriverError::new(
                ErrorKind::ResourceLimit,
                "Result page exceeds memory budget",
            ));
        }
        let fetched = self
            .client
            .request(|r| Command::Fetch(self.id, size, max, r))
            .await?;
        self.summary = fetched.summary;
        Ok(fetched.page)
    }
    async fn load_value(&mut self, handle: Handle) -> Result<Value> {
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let first = reader.read_chunk(handle, 0, MAX_VALUE_CHUNK_BYTES)?;
            if first.total_bytes > 64 * 1024 * 1024 {
                return Err(DriverError::new(
                    ErrorKind::ResourceLimit,
                    "Value exceeds detail limit",
                ));
            }
            let mut bytes = Vec::with_capacity(first.total_bytes as usize);
            bytes.extend(first.bytes);
            while bytes.len() < first.total_bytes as usize {
                bytes.extend(
                    reader
                        .read_chunk(handle, bytes.len() as u64, MAX_VALUE_CHUNK_BYTES)?
                        .bytes,
                );
            }
            if first.kind == DeferredKind::Text {
                String::from_utf8(bytes)
                    .map(Value::Text)
                    .map_err(|_| DriverError::new(ErrorKind::Query, "Invalid text encoding"))
            } else {
                Ok(Value::Binary(bytes))
            }
        })
        .await
        .map_err(|_| DriverError::new(ErrorKind::Internal, "Value worker failed"))?
    }
    fn retained_bytes_after_completion(&self) -> Option<usize> {
        let columns = std::mem::size_of::<Vec<Column>>()
            + self.columns.capacity() * std::mem::size_of::<Column>()
            + self
                .columns
                .iter()
                .map(|column| {
                    column.name.capacity()
                        + column.database_type.capacity()
                        + column.timezone.as_ref().map_or(0, String::capacity)
                })
                .sum::<usize>();
        let warnings = self.summary.warnings.capacity() * std::mem::size_of::<String>()
            + self
                .summary
                .warnings
                .iter()
                .map(String::capacity)
                .sum::<usize>();
        Some(64 * 1024 + std::mem::size_of::<Self>() + 2 * columns + 3 * warnings)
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

#[cfg(test)]
mod auxiliary_close_tests {
    use super::*;
    #[tokio::test]
    async fn close_before_auxiliary_poll_never_starts_operation() {
        let closing = Closing::default();
        let pump = tokio::spawn(std::future::pending::<()>());
        closing.request();
        let result = closing
            .auxiliary(&pump, async {
                panic!("closed operation was polled");
                #[allow(
                    unreachable_code,
                    reason = "the panic above makes the typed Ok unreachable"
                )]
                Ok::<_, DriverError>(())
            })
            .await;
        assert_eq!(result.unwrap_err().kind, ErrorKind::Disconnected);
        assert!(pump.await.unwrap_err().is_cancelled());
    }
    #[tokio::test]
    async fn close_wakes_already_pending_auxiliary_operation() {
        let closing = Arc::new(Closing::default());
        let (started, ready) = tokio::sync::oneshot::channel();
        let copy = closing.clone();
        let operation = tokio::spawn(async move {
            let pump = tokio::spawn(std::future::pending::<()>());
            let result = copy
                .auxiliary(&pump, async {
                    started.send(()).unwrap();
                    std::future::pending::<Result<()>>().await
                })
                .await;
            assert!(pump.await.unwrap_err().is_cancelled());
            result
        });
        ready.await.unwrap();
        closing.request();
        let result = tokio::time::timeout(std::time::Duration::from_secs(1), operation)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result.unwrap_err().kind, ErrorKind::Disconnected);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod reset_tests {
    use super::*;
    use choscordb_driver_api::{ServerAddress, ServerRoute};

    #[tokio::test]
    async fn a_server_that_resets_before_the_socket_options_closed_the_connection() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let (peer, _) = listener.accept().await.unwrap();
        SockRef::from(&peer)
            .set_linger(Some(std::time::Duration::ZERO))
            .unwrap();
        drop(peer);
        assert!(stream.readable().await.is_err() || stream.try_read(&mut [0]).is_err());
        let error = configure_tcp(&stream, None).unwrap_err();
        let server = ServerAddress::new("PostgreSQL", "127.0.0.1", port, ServerRoute::Direct);
        let message = server.connection_failure(&error).message;
        assert!(message.contains("closed the connection"), "{message}");
    }
}
