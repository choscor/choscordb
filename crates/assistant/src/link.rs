use crate::lines::Lines;
use crate::rpc::serve_lines;
use crate::tools::Databases;
use choscordb_driver_api::{CancelSignal, lowercase_hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinSet;

const PROTOCOL: &str = "choscordb-assistant-1";
const MAX_CONVERSATIONS: usize = 16;
const MAX_HANDSHAKE_BYTES: usize = 512;
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    address: SocketAddr,
    token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    protocol: String,
    nonce: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Challenge {
    nonce: String,
    proof: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    proof: String,
}

fn random() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn proof(token: &str, role: &str, client: &str, server: &str) -> String {
    let text = format!("{token}|{PROTOCOL}|{role}|{client}|{server}");
    lowercase_hex(&Sha256::digest(text))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub struct Link {
    endpoint: Endpoint,
    file: PathBuf,
    stop: Arc<CancelSignal>,
}

impl Link {
    pub async fn start(file: &Path, databases: Arc<dyn Databases>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let endpoint = Endpoint {
            address: listener.local_addr()?,
            token: random(),
        };
        let folder = file
            .parent()
            .ok_or_else(|| invalid("The data folder is not valid."))?;
        let mut written = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut written, &endpoint)?;
        written.persist(file).map_err(|error| error.error)?;
        let stop = CancelSignal::new();
        tokio::spawn(accept(
            listener,
            endpoint.token.clone(),
            databases,
            stop.clone(),
        ));
        Ok(Self {
            endpoint,
            file: file.to_owned(),
            stop,
        })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.request();
        if read_endpoint(&self.file).is_ok_and(|endpoint| endpoint == self.endpoint)
            && let Ok(own) = tempfile::TempPath::try_from_path(&self.file)
        {
            drop(own);
        }
    }
}

async fn accept(
    listener: TcpListener,
    token: String,
    databases: Arc<dyn Databases>,
    stop: Arc<CancelSignal>,
) {
    let token: Arc<str> = token.into();
    let mut conversations = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            () = stop.wait() => break,
            _ = conversations.join_next(), if !conversations.is_empty() => continue,
            accepted = listener.accept(), if conversations.len() < MAX_CONVERSATIONS => accepted,
        };
        let Ok((socket, _)) = accepted else {
            if tokio::time::timeout(ACCEPT_PAUSE, stop.wait())
                .await
                .is_ok()
            {
                break;
            }
            continue;
        };
        conversations.spawn(converse(
            socket,
            token.clone(),
            databases.clone(),
            stop.clone(),
        ));
    }
    drop(listener);
    while conversations.join_next().await.is_some() {}
}

async fn converse(
    socket: tokio::net::TcpStream,
    token: Arc<str>,
    databases: Arc<dyn Databases>,
    stop: Arc<CancelSignal>,
) -> io::Result<()> {
    let (reader, mut writer) = socket.into_split();
    let mut lines = Lines::new(BufReader::new(reader), MAX_HANDSHAKE_BYTES);
    tokio::time::timeout(HANDSHAKE_LIMIT, async {
        let hello: Hello = serde_json::from_slice(&lines.next().await?.unwrap_or_default())?;
        if hello.protocol != PROTOCOL {
            return Err(invalid("The hello is not valid."));
        }
        let nonce = random();
        let challenge = Challenge {
            proof: proof(&token, "server", &hello.nonce, &nonce),
            nonce,
        };
        let mut line = serde_json::to_vec(&challenge)?;
        line.push(b'\n');
        writer.write_all(&line).await?;
        let answer: Answer = serde_json::from_slice(&lines.next().await?.unwrap_or_default())?;
        if answer.proof != proof(&token, "client", &hello.nonce, &challenge.nonce) {
            return Err(invalid("The answer is not valid."));
        }
        Ok(())
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    serve_lines(lines, writer, databases, stop).await
}

#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    #[error(
        "ChoscorDB is not running, or access for AI assistants is off. Open ChoscorDB and turn it on in Settings > Connections."
    )]
    NotAvailable,
    #[error("The program that answered is not ChoscorDB. Restart ChoscorDB and try again.")]
    NotTrusted,
    #[error("Could not connect to ChoscorDB: {0}")]
    Failed(#[from] io::Error),
}

fn read_endpoint(file: &Path) -> io::Result<Endpoint> {
    Ok(serde_json::from_reader(io::BufReader::new(
        std::fs::File::open(file)?.take(MAX_HANDSHAKE_BYTES as u64),
    ))?)
}

fn send(mut socket: &TcpStream, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    socket.write_all(&line)
}

fn open(file: &Path) -> Result<io::BufReader<TcpStream>, RelayError> {
    let endpoint = read_endpoint(file).map_err(|_| RelayError::NotAvailable)?;
    if !endpoint.address.ip().is_loopback() {
        return Err(RelayError::NotTrusted);
    }
    let socket = TcpStream::connect_timeout(&endpoint.address, HANDSHAKE_LIMIT)
        .map_err(|_| RelayError::NotAvailable)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(HANDSHAKE_LIMIT))?;
    let nonce = random();
    send(
        &socket,
        &Hello {
            protocol: PROTOCOL.into(),
            nonce: nonce.clone(),
        },
    )?;
    let mut reader = io::BufReader::new(socket);
    let mut line = Vec::new();
    reader
        .by_ref()
        .take(MAX_HANDSHAKE_BYTES as u64)
        .read_until(b'\n', &mut line)
        .map_err(|_| RelayError::NotTrusted)?;
    let challenge: Challenge = serde_json::from_slice(&line).map_err(|_| RelayError::NotTrusted)?;
    if challenge.proof != proof(&endpoint.token, "server", &nonce, &challenge.nonce) {
        return Err(RelayError::NotTrusted);
    }
    send(
        reader.get_ref(),
        &Answer {
            proof: proof(&endpoint.token, "client", &nonce, &challenge.nonce),
        },
    )?;
    reader.get_ref().set_read_timeout(None)?;
    Ok(reader)
}

pub fn relay(
    file: &Path,
    mut input: impl Read + Send + 'static,
    mut output: impl Write,
) -> Result<(), RelayError> {
    let mut reader = open(file)?;
    let mut writer = reader.get_ref().try_clone()?;
    std::thread::Builder::new().spawn(move || {
        io::copy(&mut input, &mut writer).and_then(|_| writer.shutdown(Shutdown::Write))
    })?;
    loop {
        let received = reader.fill_buf()?;
        if received.is_empty() {
            return Ok(());
        }
        output.write_all(received)?;
        output.flush()?;
        let count = received.len();
        reader.consume(count);
    }
}
