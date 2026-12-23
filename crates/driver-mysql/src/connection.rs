use choscordb_driver_api::{Result, ServerAddress, TlsMode};
use choscordb_tls_material::TlsPolicy;
use mysql_async::{Conn, DriverError as MysqlDriverError, Error as MysqlError, Opts, OptsBuilder};
use std::sync::Arc;
#[derive(Clone)]
pub(super) struct Server {
    pub(super) tls: TlsPolicy,
    pub(super) address: ServerAddress,
    pub(super) tunnel: Option<Arc<super::ssh::Tunnel>>,
}
impl Server {
    pub(super) fn new(
        tls: TlsPolicy,
        address: ServerAddress,
        tunnel: Option<Arc<super::ssh::Tunnel>>,
    ) -> Self {
        Self {
            tls,
            address,
            tunnel,
        }
    }
}
pub(super) struct PendingConnection(Option<Conn>, pub(super) super::idle::Tracker);
impl PendingConnection {
    pub(super) fn new(connection: Conn) -> Self {
        Self(Some(connection), Default::default())
    }
    pub(super) fn connection(&mut self) -> &mut Conn {
        self.0.as_mut().expect("owned connection")
    }
    pub(super) fn ready(mut self) -> Conn {
        self.0.take().expect("owned connection")
    }
}
impl Drop for PendingConnection {
    fn drop(&mut self) {
        use std::{
            future::Future,
            task::{Context, Waker},
        };
        if let Some(connection) = self.0.take() {
            let mut disconnect = Box::pin(connection.disconnect());
            #[expect(
                clippy::let_underscore_must_use,
                reason = "drop cannot await; one poll starts the disconnect"
            )]
            let _ = disconnect
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()));
        }
    }
}

pub(super) async fn connect(options: Opts, server: &Server) -> Result<PendingConnection> {
    let failure = |error| {
        server
            .tunnel
            .as_ref()
            .and_then(|tunnel| tunnel.take_failure())
            .unwrap_or_else(|| super::tls::failure(server, error))
    };
    if server.tls.mode != TlsMode::Prefer {
        return connect_raw(options).await.map_err(failure);
    }
    match connect_raw(options.clone()).await {
        Ok(connection) => Ok(connection),
        Err(MysqlError::Driver(MysqlDriverError::NoClientSslFlagFromServer)) => {
            let plain: Opts = OptsBuilder::from_opts(options).ssl_opts(None).into();
            connect_raw(plain).await.map_err(failure)
        }
        Err(error) => Err(failure(error)),
    }
}

async fn connect_raw(options: Opts) -> mysql_async::Result<PendingConnection> {
    let raw = OptsBuilder::from_opts(options.clone())
        .init(Vec::<String>::new())
        .setup(Vec::<String>::new())
        .wait_timeout(Some(28_800));
    Ok(PendingConnection::new(Conn::new(raw).await?))
}
