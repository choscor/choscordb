use crate::{
    error::{invalid, lost, unreadable},
    store::Server,
};
use choscordb_driver_api::{
    ConnectionOptions, DriverError, ErrorKind, NosqlEngine, Result, Secret, ServerAddress,
    TcpRoute, TcpRouteOptions, TlsMode,
};
use choscordb_tls_material::{TlsPolicy, TrustedRoots, native_connector, ssl_unavailable};
use std::{sync::OnceLock, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::Instant,
};
use tokio_native_tls::TlsConnector;

const PLAIN_REPLY: usize = 1024;
const PLAIN_PROBE_DELAY: Duration = Duration::from_millis(500);
const PREFERRED_TLS_WAIT: Duration = Duration::from_secs(5);

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub struct Login {
    pub user: String,
    pub password: Option<Secret>,
    pub database: String,
}

pub struct Endpoint {
    engine: NosqlEngine,
    route: TcpRoute,
    host: String,
    port: u16,
    tls: Option<TlsConnector>,
    policy: TlsPolicy,
    connect_timeout: Duration,
    server: ServerAddress,
    answered: OnceLock<()>,
    plain_greeting: &'static [u8],
}

pub(crate) struct Target {
    route: TcpRouteOptions,
    login: Login,
    tls: TlsMode,
    policy: TlsPolicy,
    connector: Option<TlsConnector>,
}

impl Target {
    pub(crate) async fn read(options: ConnectionOptions, engine: NosqlEngine) -> Result<Self> {
        let label = engine.traits().label;
        let ConnectionOptions::Nosql {
            engine: chosen,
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
            return Err(invalid(format!("{label} connection options are required.")));
        };
        if chosen != engine {
            return Err(invalid(format!("{label} connection options are required.")));
        }
        let policy = TlsPolicy {
            mode: tls.clone(),
            roots: TrustedRoots::for_file(root_certificate.as_ref()),
        };
        let connector = match tls {
            TlsMode::Disable => None,
            _ => Some(native_connector(tls.clone(), root_certificate, tls_identity).await?),
        };
        Ok(Self {
            route: TcpRouteOptions {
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
            .validate()?,
            login: Login {
                user,
                password,
                database,
            },
            tls,
            policy,
            connector: connector.map(Into::into),
        })
    }

    pub(crate) fn connect_timeout(&self) -> Duration {
        self.route.connect_timeout()
    }

    pub(crate) fn server_address(&self, engine: NosqlEngine) -> ServerAddress {
        self.route.server_address(engine.traits().label)
    }

    pub(crate) async fn open<S: Server>(self, fresh: bool) -> Result<(Endpoint, Login)> {
        let engine = S::ENGINE;
        let server = self.server_address(engine);
        let host = self.route.host.clone();
        let port = self.route.port;
        let connect_timeout = self.connect_timeout();
        let mut endpoint = Endpoint {
            engine,
            route: self.route.open(fresh).await?,
            host,
            port,
            tls: self.connector,
            policy: self.policy,
            connect_timeout,
            server,
            answered: OnceLock::new(),
            plain_greeting: S::PLAIN_GREETING,
        };
        if self.tls == TlsMode::Prefer {
            endpoint.choose_transport().await?;
        }
        Ok((endpoint, self.login))
    }
}

const HTTPS_PORT_REPLIES: [&str; 2] = [
    "Client sent an HTTP request to an HTTPS server",
    "The plain HTTP request was sent to HTTPS port",
];

pub(crate) fn asks_for_ssl(reply: &[u8]) -> bool {
    let text = String::from_utf8_lossy(reply.get(..PLAIN_REPLY).unwrap_or(reply));
    HTTPS_PORT_REPLIES.iter().any(|known| text.contains(known))
}

impl Endpoint {
    async fn tcp(&self) -> Result<TcpStream> {
        let connect = async {
            let stream = TcpStream::connect((self.route.host.as_str(), self.route.port)).await?;
            stream.set_nodelay(true)?;
            Ok(stream)
        };
        connect
            .await
            .map_err(|error: std::io::Error| self.route_failure_or(|| self.failure(&error)))
    }

    fn route_failure_or(&self, other: impl FnOnce() -> DriverError) -> DriverError {
        self.route.take_failure().unwrap_or_else(other)
    }

    fn failure(&self, error: &std::io::Error) -> DriverError {
        self.server.connection_failure(error)
    }

    async fn answers_without_tls(&self) -> bool {
        let greeting = self.plain_greeting;
        let answer = async {
            let mut stream = self.tcp().await.ok()?;
            stream.write_all(greeting).await.ok()?;
            let mut reply = vec![0; PLAIN_REPLY];
            let length = stream.read(&mut reply).await.ok()?;
            reply.truncate(length);
            Some(reply)
        };
        if !greeting.is_empty() {
            let reply = answer.await.unwrap_or_default();
            if reply.first().is_some_and(u8::is_ascii_graphic) && !asks_for_ssl(&reply) {
                return true;
            }
        }
        std::future::pending().await
    }

    async fn choose_transport(&mut self) -> Result<()> {
        let Some(tls) = &self.tls else {
            return Ok(());
        };
        let stream = self.tcp().await?;
        let secure = async {
            tokio::select! {
                secure = tls.connect(&self.host, stream) => secure.is_ok(),
                plain = self.answers_without_tls() => !plain,
            }
        };
        let secure = tokio::time::timeout(PREFERRED_TLS_WAIT, secure).await;
        if secure != Ok(true) {
            self.tls = None;
        }
        Ok(())
    }

    fn handshake_failure(&self, detail: &str) -> DriverError {
        let lower = detail.to_lowercase();
        let ended = lower.contains("unexpected eof") || lower.contains("connection reset");
        if ended && self.route.forwarded() {
            return self.server.closed_early();
        }
        if ended || lower.contains("wrong version number") {
            return ssl_unavailable();
        }
        self.policy.handshake_failure(detail)
    }

    async fn secured(&self) -> Result<Box<dyn Stream>> {
        let stream = self.tcp().await?;
        let Some(tls) = &self.tls else {
            return Ok(Box::new(stream));
        };
        let refused = async {
            tokio::time::sleep_until(Instant::now() + PLAIN_PROBE_DELAY).await;
            self.answers_without_tls().await
        };
        tokio::select! {
            secure = tls.connect(&self.host, stream) => match secure {
                Ok(stream) => Ok(Box::new(stream)),
                Err(error) => Err(self
                    .route_failure_or(|| self.handshake_failure(&error.to_string()))),
            },
            _ = refused => Err(ssl_unavailable()),
        }
    }

    pub async fn stream(&self) -> Result<Box<dyn Stream>> {
        tokio::time::timeout(self.connect_timeout, self.secured())
            .await
            .map_err(|_| self.server.timed_out())?
    }

    pub fn is_encrypted(&self) -> bool {
        self.tls.is_some()
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let usual = if self.is_encrypted() { 443 } else { 80 };
        if self.port == usual {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    pub fn has_answered(&self) -> bool {
        self.answered.get().is_some()
    }

    pub fn answered(&self) {
        self.answered.get_or_init(|| ());
    }

    pub fn unreadable(&self) -> DriverError {
        match self.answered.get() {
            Some(()) => unreadable(self.engine.traits().label),
            None => self.stranger(),
        }
    }

    pub fn stranger(&self) -> DriverError {
        self.failure(&std::io::ErrorKind::InvalidData.into())
    }

    pub fn exchange_failure(&self, error: &std::io::Error) -> DriverError {
        self.route_failure_or(|| {
            if self.answered.get().is_some() {
                return lost(self.engine.traits().label);
            }
            let mut failure = self.failure(error);
            if self.policy.mode == TlsMode::Disable && failure.kind == ErrorKind::Connection {
                failure
                    .message
                    .push_str(" If the server needs SSL, turn on Use SSL.");
            }
            failure
        })
    }
}
