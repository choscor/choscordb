use crate::{
    endpoint::{Endpoint, Login, asks_for_ssl},
    error::invalid,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use choscordb_driver_api::{DriverError, ErrorKind, Result};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    HeaderMap, Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    client::conn::http1::{self, SendRequest},
    header::{CONTENT_LENGTH, HOST, HeaderName, HeaderValue},
};
use hyper_util::rt::TokioIo;
use tokio::task::JoinHandle;

const MAX_REPLY: usize = 256 * 1024 * 1024;

pub const HTTP_GREETING: &[u8] = b"GET / HTTP/1.0\r\n\r\n";

pub fn authorization(login: &Login, token: &str) -> Option<String> {
    let password = login.password.as_ref().map(|secret| secret.expose());
    match (login.user.as_str(), password) {
        ("", None | Some("")) => None,
        ("", Some(secret)) => Some(format!("{token} {secret}")),
        (user, password) => {
            let pair = format!("{user}:{}", password.unwrap_or_default());
            Some(format!("Basic {}", STANDARD.encode(pair)))
        }
    }
}

pub struct HttpRequest<'a> {
    pub method: Method,
    pub path: &'a str,
    pub headers: &'a [(HeaderName, String)],
    pub body: &'a [u8],
}

#[derive(Debug)]
pub struct HttpReply {
    pub status: u16,
    pub body: Bytes,
    headers: HeaderMap,
}

impl HttpReply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn denies_a_request(&self) -> bool {
        (400..500).contains(&self.status) && !matches!(self.status, 401 | 403)
    }
}

struct Channel {
    sender: SendRequest<Full<Bytes>>,
    ended: JoinHandle<hyper::Result<()>>,
}

impl Channel {
    async fn failure(self, endpoint: &Endpoint, error: hyper::Error) -> DriverError {
        drop(self.sender);
        let error = match self.ended.await {
            Ok(Err(ended)) if error.is_canceled() || error.is_closed() => ended,
            _ => error,
        };
        failure(endpoint, &cause(&error))
    }
}

#[derive(Default)]
pub struct Http {
    channel: Option<Channel>,
    lost: bool,
}

fn value(text: &str) -> Result<HeaderValue> {
    let mut value = HeaderValue::from_bytes(text.as_bytes()).map_err(|_| {
        invalid("The username, the password or the host has a character that HTTP does not accept.")
    })?;
    value.set_sensitive(true);
    Ok(value)
}

fn request(endpoint: &Endpoint, sent: &HttpRequest<'_>) -> Result<Request<Full<Bytes>>> {
    let mut request = Request::builder()
        .method(sent.method.clone())
        .uri(sent.path)
        .header(HOST, value(&endpoint.authority())?)
        .header(CONTENT_LENGTH, sent.body.len());
    for (name, text) in sent.headers {
        request = request.header(name, value(text)?);
    }
    request
        .body(Full::new(Bytes::copy_from_slice(sent.body)))
        .map_err(|_| invalid("The path of the request is not valid."))
}

fn cause(error: &hyper::Error) -> std::io::Error {
    let mut error = error;
    let mut source = std::error::Error::source(error);
    while let Some(found) = source {
        if let Some(error) = found.downcast_ref::<std::io::Error>() {
            return error.kind().into();
        }
        error = found.downcast_ref::<hyper::Error>().unwrap_or(error);
        source = found.source();
    }
    if error.is_incomplete_message() || error.is_closed() || error.is_canceled() {
        std::io::ErrorKind::UnexpectedEof.into()
    } else {
        std::io::ErrorKind::InvalidData.into()
    }
}

fn failure(endpoint: &Endpoint, error: &std::io::Error) -> DriverError {
    if error.kind() == std::io::ErrorKind::InvalidData {
        endpoint.unreadable()
    } else {
        endpoint.exchange_failure(error)
    }
}

async fn read(endpoint: &Endpoint, response: Response<Incoming>) -> Result<HttpReply> {
    let (head, body) = response.into_parts();
    let body = Limited::new(body, MAX_REPLY)
        .collect()
        .await
        .map_err(|error| match error.downcast_ref::<hyper::Error>() {
            Some(error) => failure(endpoint, &cause(error)),
            None => DriverError::new(
                ErrorKind::ResourceLimit,
                "The reply is larger than 256 MB. Ask for a part of the data.",
            ),
        })?;
    let body = body.to_bytes();
    if !endpoint.is_encrypted() && head.status == StatusCode::BAD_REQUEST && asks_for_ssl(&body) {
        return Err(endpoint.exchange_failure(&std::io::ErrorKind::UnexpectedEof.into()));
    }
    endpoint.answered();
    Ok(HttpReply {
        status: head.status.as_u16(),
        headers: head.headers,
        body,
    })
}

async fn open(endpoint: &Endpoint) -> Result<Channel> {
    let stream = TokioIo::new(endpoint.stream().await?);
    let (sender, connection) = http1::handshake(stream)
        .await
        .map_err(|error| failure(endpoint, &cause(&error)))?;
    Ok(Channel {
        sender,
        ended: tokio::spawn(connection),
    })
}

impl Http {
    pub fn is_lost(&self) -> bool {
        self.lost
    }

    pub fn stop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.ended.abort();
        }
        self.lost = false;
    }

    async fn exchange(&mut self, endpoint: &Endpoint, sent: &HttpRequest<'_>) -> Result<HttpReply> {
        let mut request = request(endpoint, sent)?;
        let mut kept = self
            .channel
            .take()
            .filter(|channel| !channel.sender.is_closed());
        loop {
            let (mut channel, reused) = match kept.take() {
                Some(channel) => (channel, true),
                None => (open(endpoint).await?, false),
            };
            let ready = channel.sender.ready().await;
            let answer = match ready {
                Ok(()) => channel.sender.try_send_request(request).await,
                Err(_) if reused => continue,
                Err(error) => return Err(channel.failure(endpoint, error).await),
            };
            match answer {
                Ok(response) => {
                    let reply = read(endpoint, response).await?;
                    self.channel = Some(channel);
                    return Ok(reply);
                }
                Err(mut refused) => match refused.take_message() {
                    Some(unsent) if reused => request = unsent,
                    _ => return Err(channel.failure(endpoint, refused.into_error()).await),
                },
            }
        }
    }

    pub async fn send(&mut self, endpoint: &Endpoint, sent: &HttpRequest<'_>) -> Result<HttpReply> {
        let answered = endpoint.has_answered();
        let reply = self.exchange(endpoint, sent).await;
        if let Err(error) = &reply {
            self.lost = answered && error.kind == ErrorKind::Disconnected;
        }
        reply
    }
}
