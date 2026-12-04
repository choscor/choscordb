use crate::{DriverError, ErrorKind, Result, Secret, SocksProxy, connect_socks};
use std::{sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    task::{JoinHandle, JoinSet},
};
pub struct SocksRelay {
    port: u16,
    worker: JoinHandle<()>,
}
impl SocksRelay {
    pub fn port(&self) -> u16 {
        self.port
    }
    pub async fn open(
        settings: SocksProxy,
        secret: Option<Secret>,
        host: String,
        port: u16,
        timeout: Duration,
    ) -> Result<Arc<Self>> {
        let first = connect_socks(&settings, secret.as_ref(), &host, port, timeout).await?;
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| DriverError::new(ErrorKind::Connection, "Cannot bind the proxy relay"))?;
        let local_port = listener
            .local_addr()
            .map_err(|_| DriverError::new(ErrorKind::Connection, "Cannot inspect the proxy relay"))?
            .port();
        let secret = secret.map(Arc::new);
        let worker = tokio::spawn(async move {
            let mut first = Some(first);
            let mut clients = JoinSet::new();
            loop {
                tokio::select! {
                    accepted=listener.accept()=>{
                        let Ok((mut socket,_))=accepted else {break};
                        if clients.len()>=32 {drop(socket);continue;}
                        let ready=first.take();let settings=settings.clone();let secret=secret.clone();let host=host.clone();
                        clients.spawn(async move {
                            let mut remote=if let Some(ready)=ready {ready} else {
                                let connecting=connect_socks(&settings,secret.as_deref(),&host,port,timeout);
                                tokio::pin!(connecting);
                                let mut byte=[0];
                                let result=tokio::select! {
                                    result=&mut connecting=>result,
                                    ready=socket.peek(&mut byte)=>{
                                        if !matches!(ready,Ok(n) if n>0) {return;}
                                        connecting.await
                                    },
                                };
                                let Ok(remote)=result else {return};remote
                            };
                            #[expect(clippy::let_underscore_must_use, reason = "the relay ends when a peer closes or resets; the client sees the closed socket")]
                            let _=tokio::io::copy_bidirectional(&mut socket,&mut remote).await;
                        });
                    },
                    _=clients.join_next(),if !clients.is_empty()=>{},
                }
            }
        });
        Ok(Arc::new(Self {
            port: local_port,
            worker,
        }))
    }
}
impl Drop for SocksRelay {
    fn drop(&mut self) {
        self.worker.abort();
    }
}
