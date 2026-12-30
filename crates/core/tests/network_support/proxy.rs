use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, tcp::OwnedReadHalf, tcp::OwnedWriteHalf},
    sync::watch,
    task::{JoinHandle, JoinSet},
};

const CHUNK: usize = 16 * 1024;
const SLOW_CHUNK: usize = 97;
const SLOW_DELAY: std::time::Duration = std::time::Duration::from_millis(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Open,
    Slow,
    Silent,
    Closed,
    Reset,
}

pub struct FaultProxy {
    pub address: SocketAddr,
    link: watch::Sender<Link>,
    sent: Arc<Mutex<Vec<u8>>>,
    worker: JoinHandle<()>,
}

impl FaultProxy {
    pub async fn start(target: u16) -> Self {
        Self::bind("127.0.0.1:0", target).await.unwrap()
    }

    pub async fn bind(listen: &str, target: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(listen).await?;
        let address = listener.local_addr()?;
        let (link, state) = watch::channel(Link::Open);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let record = sent.clone();
        let worker = tokio::spawn(async move {
            let mut clients = JoinSet::new();
            while let Ok((client, _)) = listener.accept().await {
                clients.spawn(relay(client, target, state.clone(), record.clone()));
            }
        });
        Ok(Self {
            address,
            link,
            sent,
            worker,
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    pub fn set(&self, link: Link) {
        self.link.send_replace(link);
    }

    pub fn sent_in_clear(&self, text: &str) -> bool {
        assert!(text.len() >= 4, "a short text can occur in encrypted bytes");
        let sent = self.sent.lock().unwrap();
        let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let whole = text.len() / 3 * 3;
        let encoded = STANDARD.encode(&text.as_bytes()[..whole]);
        [text.as_bytes(), &wide, encoded.as_bytes()]
            .iter()
            .any(|needle| sent.windows(needle.len()).any(|window| window == *needle))
    }
}

impl Drop for FaultProxy {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

async fn relay(
    client: TcpStream,
    target: u16,
    mut link: watch::Receiver<Link>,
    record: Arc<Mutex<Vec<u8>>>,
) {
    client.set_nodelay(true).unwrap();
    if *link.borrow() == Link::Reset {
        client.set_zero_linger().unwrap();
        return;
    }
    let Ok(server) = TcpStream::connect(("127.0.0.1", target)).await else {
        return;
    };
    server.set_nodelay(true).unwrap();
    let (client_read, mut client_write) = client.into_split();
    let (server_read, mut server_write) = server.into_split();
    let state = link.clone();
    tokio::select! {
        () = copy(client_read, &mut server_write, link.clone(), Some(record)) => {},
        () = copy(server_read, &mut client_write, state, None) => {},
        _ = link.wait_for(|link| matches!(link, Link::Closed | Link::Reset)) => {},
    }
    if *link.borrow() == Link::Reset {
        client_write.as_ref().set_zero_linger().unwrap();
    }
}

async fn pass(link: &mut watch::Receiver<Link>) {
    while *link.borrow_and_update() == Link::Silent && link.changed().await.is_ok() {}
}

async fn copy(
    mut from: OwnedReadHalf,
    to: &mut OwnedWriteHalf,
    mut link: watch::Receiver<Link>,
    record: Option<Arc<Mutex<Vec<u8>>>>,
) {
    let mut buffer = vec![0; CHUNK];
    while let Ok(read) = from.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        if let Some(record) = &record {
            record.lock().unwrap().extend_from_slice(&buffer[..read]);
        }
        pass(&mut link).await;
        let slow = *link.borrow() == Link::Slow;
        let size = if slow { SLOW_CHUNK } else { CHUNK };
        for part in buffer[..read].chunks(size) {
            if slow {
                tokio::time::sleep(SLOW_DELAY).await;
            }
            if to.write_all(part).await.is_err() {
                return;
            }
        }
    }
    pass(&mut link).await;
}
