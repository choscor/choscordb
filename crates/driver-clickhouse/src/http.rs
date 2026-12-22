use crate::error::{lost, refused, unreadable};
use bytes::{Bytes, BytesMut};
use choscordb_driver_api::{
    DriverError, ErrorKind, Result, Secret, ServerAddress, TcpRoute, TlsMode,
};
use choscordb_tls_material::{TlsPolicy, ssl_unavailable};
use http_body_util::{BodyExt, Full};
use hyper::{
    HeaderMap, Request, StatusCode,
    body::Incoming,
    client::conn::http1::{self, SendRequest},
    header::{CONTENT_LENGTH, HOST, HeaderValue},
};
use hyper_util::rt::TokioIo;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    task::JoinHandle,
    time::Instant,
};
use tokio_native_tls::TlsConnector;

const PREFERRED_TLS_WAIT: Duration = Duration::from_secs(5);
const DEFAULT_KEEP_ALIVE: Duration = Duration::from_secs(3);
const MAX_ERROR_BODY: usize = 64 * 1024;
const MAX_LINE: usize = 256 * 1024 * 1024;
const EXCEPTION: &[u8] = b"__exception__\r";
pub(crate) const ROWS_FORMAT: &str = "TabSeparatedWithNamesAndTypes";

pub(crate) struct Endpoint {
    pub(crate) route: TcpRoute,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) user: String,
    pub(crate) password: Option<Secret>,
    pub(crate) tls: Option<TlsConnector>,
    pub(crate) policy: TlsPolicy,
    pub(crate) connect_timeout: Duration,
    pub(crate) server: ServerAddress,
    pub(crate) answered: AtomicBool,
}

pub(crate) struct Channel {
    sender: SendRequest<Full<Bytes>>,
    ended: JoinHandle<hyper::Result<()>>,
    expires: Instant,
}

fn header(value: &str, name: &str) -> Result<HeaderValue> {
    let mut value = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| {
        DriverError::new(
            ErrorKind::InvalidInput,
            format!("The {name} has a character that ClickHouse does not accept"),
        )
    })?;
    value.set_sensitive(true);
    Ok(value)
}

async fn channel(
    io: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
) -> hyper::Result<Channel> {
    let (sender, connection) = http1::handshake(TokioIo::new(io)).await?;
    Ok(Channel {
        sender,
        ended: tokio::spawn(connection),
        expires: Instant::now() + DEFAULT_KEEP_ALIVE,
    })
}

impl Endpoint {
    fn route_failure_or(&self, other: impl FnOnce() -> DriverError) -> DriverError {
        self.route.take_failure().unwrap_or_else(other)
    }

    async fn tcp(&self) -> Result<TcpStream> {
        let connect = async {
            let stream = TcpStream::connect((self.route.host.as_str(), self.route.port)).await?;
            stream.set_nodelay(true)?;
            Ok(stream)
        };
        connect.await.map_err(|error: std::io::Error| {
            self.route_failure_or(|| self.server.connection_failure(&error))
        })
    }

    fn exchange_failure(&self, error: &hyper::Error) -> DriverError {
        self.route_failure_or(|| {
            if self.answered.load(Ordering::Relaxed) {
                return lost(&failure_text(error));
            }
            let cause = std::error::Error::source(error)
                .and_then(|cause| cause.downcast_ref::<hyper::Error>())
                .unwrap_or(error);
            let mut failure = if cause.is_incomplete_message() || cause.is_canceled() {
                self.server.closed_early()
            } else {
                self.server.connection_failure(cause)
            };
            if self.policy.mode == TlsMode::Disable {
                failure
                    .message
                    .push_str(" If the port uses HTTPS, turn on Use SSL.");
            }
            failure
        })
    }

    pub(crate) async fn choose_transport(&mut self) -> Result<()> {
        if self.policy.mode != TlsMode::Prefer {
            return Ok(());
        }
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
        let detail_lower = detail.to_lowercase();
        if detail_lower.contains("unexpected eof") {
            return self.server.closed_early();
        }
        if detail_lower.contains("wrong version number") {
            let mut failure = ssl_unavailable();
            failure
                .message
                .push_str(" The HTTPS port of ClickHouse is usually 8443.");
            return failure;
        }
        self.policy.handshake_failure(detail)
    }

    pub(crate) async fn open(&self) -> Result<Channel> {
        let connect = async {
            let stream = self.tcp().await?;
            match &self.tls {
                None => channel(stream)
                    .await
                    .map_err(|error| self.exchange_failure(&error)),
                Some(tls) => {
                    let stream = tls.connect(&self.host, stream).await.map_err(|error| {
                        self.route_failure_or(|| self.handshake_failure(&error.to_string()))
                    })?;
                    channel(stream)
                        .await
                        .map_err(|error| self.exchange_failure(&error))
                }
            }
        };
        tokio::time::timeout(self.connect_timeout, connect)
            .await
            .map_err(|_| self.server.timed_out())?
    }

    fn request(&self, query: &str, sql: &Bytes) -> Result<Request<Full<Bytes>>> {
        let host = if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        };
        let mut request = Request::post(format!("/?{query}"))
            .header(HOST, header(&host, "host")?)
            .header(CONTENT_LENGTH, sql.len())
            .header("X-ClickHouse-User", header(&self.user, "user name")?);
        if let Some(password) = &self.password {
            request = request.header("X-ClickHouse-Key", header(password.expose(), "password")?);
        }
        request
            .body(Full::new(sql.clone()))
            .map_err(|_| DriverError::new(ErrorKind::Internal, "Cannot make the HTTP request"))
    }

    pub(crate) async fn post(
        &self,
        channel: &mut Option<Channel>,
        query: &str,
        sql: Bytes,
    ) -> Result<Reply> {
        let mut request = self.request(query, &sql)?;
        let mut kept = channel
            .take()
            .filter(|kept| Instant::now() < kept.expires && kept.sender.is_ready());
        loop {
            let (mut active, reused) = match kept.take() {
                Some(active) => (active, true),
                None => (self.open().await?, false),
            };
            match active.sender.try_send_request(request).await {
                Ok(response) => {
                    let (head, body) = response.into_parts();
                    let keep = keep_alive(&head.headers);
                    active.expires = Instant::now() + keep;
                    *channel = Some(active);
                    let reply =
                        Reply::accept(head.status, head.headers, body, &self.server).await?;
                    self.answered.store(true, Ordering::Relaxed);
                    return Ok(reply);
                }
                Err(mut failure) => match failure.take_message() {
                    Some(unsent) if reused => request = unsent,
                    _ => {
                        drop(active.sender);
                        let failure = match active.ended.await {
                            Ok(Err(cause)) if failure.error().is_canceled() => cause,
                            _ => failure.into_error(),
                        };
                        return Err(self.exchange_failure(&failure));
                    }
                },
            }
        }
    }
}

fn failure_text(error: &hyper::Error) -> String {
    match std::error::Error::source(error) {
        Some(cause) => format!("{error}: {cause}"),
        None => error.to_string(),
    }
}

fn keep_alive(headers: &HeaderMap) -> Duration {
    headers
        .get("keep-alive")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .find_map(|part| part.trim().strip_prefix("timeout="))
        })
        .and_then(|seconds| seconds.parse::<u64>().ok())
        .map_or(DEFAULT_KEEP_ALIVE, Duration::from_secs)
        .saturating_sub(Duration::from_secs(1))
}

pub(crate) struct Reply {
    pub(crate) format: Option<String>,
    pub(crate) written_rows: Option<u64>,
    tag: Option<Vec<u8>>,
    body: Incoming,
    buffer: BytesMut,
    searched: usize,
    held: VecDeque<Bytes>,
    last: Bytes,
    ended: bool,
}

fn text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get(name)?.to_str().ok().map(str::to_owned)
}

fn written_rows(headers: &HeaderMap) -> Option<u64> {
    let summary: serde_json::Value =
        serde_json::from_str(&text(headers, "x-clickhouse-summary")?).ok()?;
    summary.get("written_rows")?.as_str()?.parse().ok()
}

impl Reply {
    async fn accept(
        status: StatusCode,
        headers: HeaderMap,
        body: Incoming,
        server: &ServerAddress,
    ) -> Result<Self> {
        let mut reply = Self {
            format: text(&headers, "x-clickhouse-format"),
            written_rows: written_rows(&headers),
            tag: text(&headers, "x-clickhouse-exception-tag").map(|tag| (tag + "\r").into_bytes()),
            body,
            buffer: BytesMut::new(),
            searched: 0,
            held: VecDeque::new(),
            last: Bytes::new(),
            ended: false,
        };
        if status.is_success() && headers.contains_key("x-clickhouse-query-id") {
            return Ok(reply);
        }
        while reply.buffer.len() < MAX_ERROR_BODY && reply.fill().await? {}
        Err(refused(server, &String::from_utf8_lossy(&reply.buffer)))
    }

    async fn fill(&mut self) -> Result<bool> {
        loop {
            match self.body.frame().await {
                None => {
                    self.ended = true;
                    return Ok(false);
                }
                Some(Ok(frame)) => {
                    if let Some(data) = frame.data_ref() {
                        self.buffer.extend_from_slice(data);
                        return Ok(true);
                    }
                }
                Some(Err(error)) => {
                    let tail = [&self.last[..], b"\n", &self.buffer[..]].concat();
                    return Err(crate::error::exception(&String::from_utf8_lossy(&tail))
                        .unwrap_or_else(|| lost(&failure_text(&error))));
                }
            }
        }
    }

    async fn raw_line(&mut self) -> Result<Option<Bytes>> {
        loop {
            if let Some(offset) = self
                .buffer
                .get(self.searched..)
                .unwrap_or_default()
                .iter()
                .position(|byte| *byte == b'\n')
            {
                let mut line = self.buffer.split_to(self.searched + offset + 1);
                line.truncate(line.len() - 1);
                self.searched = 0;
                return Ok(Some(line.freeze()));
            }
            self.searched = self.buffer.len();
            if self.searched > MAX_LINE {
                return Err(crate::error::over_budget());
            }
            if self.ended || !self.fill().await? {
                self.searched = 0;
                return Ok((!self.buffer.is_empty()).then(|| self.buffer.split().freeze()));
            }
        }
    }

    async fn exception(&mut self) -> Result<DriverError> {
        let mut text = Vec::new();
        while let Some(line) = self.raw_line().await? {
            if line == EXCEPTION || text.len() > MAX_ERROR_BODY {
                break;
            }
            text.extend_from_slice(&line);
            text.push(b'\n');
        }
        Ok(crate::error::exception(&String::from_utf8_lossy(&text))
            .unwrap_or_else(|| unreadable("an error")))
    }

    pub(crate) async fn line(&mut self) -> Result<Option<Bytes>> {
        let line = match self.held.pop_front() {
            Some(line) => Some(line),
            None => self.raw_line().await?,
        };
        let Some(line) = line else {
            return Ok(None);
        };
        if self.tag.is_some() && self.held.is_empty() && line.ends_with(b"\r") {
            if let Some(marker) = self.raw_line().await? {
                self.held.push_back(marker);
            }
            if self.held.front().is_some_and(|marker| marker == EXCEPTION) {
                let tag = self.raw_line().await?;
                if tag.as_deref() == self.tag.as_deref() {
                    return Err(self.exception().await?);
                }
                self.held.extend(tag);
            }
        }
        self.last = line.clone();
        Ok(Some(line))
    }

    pub(crate) async fn finish(&mut self) -> Result<()> {
        while self.line().await?.is_some() {}
        Ok(())
    }
}
