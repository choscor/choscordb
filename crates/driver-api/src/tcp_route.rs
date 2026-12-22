use crate::{
    DriverError, ErrorKind, Result, Secret, ServerAddress, SocksProxy, SocksRelay, SshForward,
    SshLocalForward, SshTunnel, tcp_host, validate_socks_secret,
};
use std::{collections::BTreeMap, net::Ipv4Addr, sync::Arc, time::Duration};

pub struct TcpRouteOptions {
    pub host: String,
    pub port: u16,
    pub proxy: Option<SocksProxy>,
    pub proxy_secret: Option<Secret>,
    pub ssh: Option<SshTunnel>,
    pub ssh_secret: Option<Secret>,
    pub ssh_jump_secrets: BTreeMap<String, Secret>,
    pub ssh_private_key: Option<Secret>,
    pub ssh_jump_private_keys: BTreeMap<String, Secret>,
}

pub struct TcpRoute {
    pub host: String,
    pub port: u16,
    forwarded: bool,
    tunnel: Option<Arc<SshLocalForward>>,
    _relay: Option<Arc<SocksRelay>>,
}

impl TcpRoute {
    pub fn take_failure(&self) -> Option<DriverError> {
        self.tunnel
            .as_ref()
            .and_then(|tunnel| tunnel.take_failure())
    }

    pub fn forwarded(&self) -> bool {
        self.forwarded
    }
}

impl TcpRouteOptions {
    pub fn validate(mut self) -> Result<Self> {
        self.host = tcp_host(&self.host)?.to_owned();
        if let Some(proxy) = &self.proxy {
            proxy.validate_transport(&self.host, self.port, self.ssh.is_some())?;
            validate_socks_secret(proxy, self.proxy_secret.as_ref())?;
        }
        if let Some(settings) = &self.ssh {
            settings.validate()?;
        }
        if self.port == 0 {
            return Err(DriverError::new(
                ErrorKind::InvalidInput,
                "Enter a port from 1 to 65535",
            ));
        }
        Ok(self)
    }

    pub fn server_address(&self, product: &'static str) -> ServerAddress {
        ServerAddress::routed(
            product,
            &self.host,
            self.port,
            self.ssh.as_ref(),
            self.proxy.as_ref(),
        )
    }

    pub fn connect_timeout(&self) -> Duration {
        SshTunnel::connect_timeout(self.ssh.as_ref())
    }

    pub async fn open(self, fresh: bool) -> Result<TcpRoute> {
        let connect_timeout = self.connect_timeout();
        let Self {
            host,
            port,
            proxy,
            proxy_secret,
            ssh,
            ssh_secret,
            ssh_jump_secrets,
            ssh_private_key,
            ssh_jump_private_keys,
        } = self;
        if let Some(settings) = &ssh {
            if fresh {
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
            let tunnel = SshLocalForward::open(
                settings,
                ssh_secret.as_ref(),
                &ssh_jump_secrets,
                ssh_private_key.as_ref(),
                &ssh_jump_private_keys,
                &host,
                port,
            )
            .await?;
            let address = tunnel.connect_address();
            return Ok(TcpRoute {
                host: address.ip().to_string(),
                port: address.port(),
                forwarded: true,
                tunnel: Some(tunnel),
                _relay: None,
            });
        }
        if let Some(settings) = proxy {
            let relay =
                SocksRelay::open(settings, proxy_secret, host, port, connect_timeout).await?;
            return Ok(TcpRoute {
                host: Ipv4Addr::LOCALHOST.to_string(),
                port: relay.port(),
                forwarded: true,
                tunnel: None,
                _relay: Some(relay),
            });
        }
        Ok(TcpRoute {
            host,
            port,
            forwarded: false,
            tunnel: None,
            _relay: None,
        })
    }
}
