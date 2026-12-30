use crate::error::{invalid, lost, unreadable};
use choscordb_driver_api::{
    ConnectionOptions, DriverError, ErrorKind, NosqlEngine, Result, Secret, ServerAddress,
    TcpRoute, TcpRouteOptions, TlsMode,
};
use choscordb_tls_material::{TlsPolicy, TrustedRoots, native_connector, ssl_unavailable};
use std::{sync::OnceLock, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
};
use tokio_native_tls::TlsConnector;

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
    tls: Option<TlsConnector>,
    policy: TlsPolicy,
    connect_timeout: Duration,
    server: ServerAddress,
    answered: OnceLock<()>,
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

    pub(crate) async fn open(self, engine: NosqlEngine, fresh: bool) -> Result<(Endpoint, Login)> {
        let server = self.server_address(engine);
        let host = self.route.host.clone();
        let connect_timeout = self.connect_timeout();
        let mut endpoint = Endpoint {
            engine,
            route: self.route.open(fresh).await?,
            host,
            tls: self.connector,
            policy: self.policy,
            connect_timeout,
            server,
            answered: OnceLock::new(),
        };
        if self.tls == TlsMode::Prefer {
            endpoint.choose_transport().await?;
        }
        Ok((endpoint, self.login))
    }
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

    async fn choose_transport(&mut self) -> Result<()> {
        let Some(tls) = &self.tls else {
            return Ok(());
        };
        let stream = self.tcp().await?;
        let secure =
            tokio::time::timeout(PREFERRED_TLS_WAIT, tls.connect(&self.host, stream)).await;
        if !matches!(secure, Ok(Ok(_))) {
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
        let stream = tls.connect(&self.host, stream).await.map_err(|error| {
            self.route_failure_or(|| self.handshake_failure(&error.to_string()))
        })?;
        Ok(Box::new(stream))
    }

    pub async fn stream(&self) -> Result<Box<dyn Stream>> {
        tokio::time::timeout(self.connect_timeout, self.secured())
            .await
            .map_err(|_| self.server.timed_out())?
    }

    pub fn is_encrypted(&self) -> bool {
        self.tls.is_some()
    }

    pub fn answered(&self) {
        self.answered.get_or_init(|| ());
    }

    pub fn unreadable(&self) -> DriverError {
        match self.answered.get() {
            Some(()) => unreadable(self.engine.traits().label),
            None => self.failure(&std::io::ErrorKind::InvalidData.into()),
        }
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
