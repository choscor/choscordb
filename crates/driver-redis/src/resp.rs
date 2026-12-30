use choscordb_driver_api::{DriverError, ErrorKind, Result};
use choscordb_nosql::{Endpoint, Stream};
use std::{future::Future, io, pin::Pin};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const MAX_LINE: u64 = 64 * 1024;
const MAX_REPLY: usize = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 32;
const NESTED: usize = std::mem::size_of::<Reply>();

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Reply {
    Null,
    Status(String),
    Failure(String),
    Integer(i64),
    Real(f64),
    Bool(bool),
    Text(Vec<u8>),
    Number(String),
    List(Vec<Reply>),
    Map(Vec<(Reply, Reply)>),
}

type Reading<'a, T> = Pin<Box<dyn Future<Output = io::Result<T>> + Send + 'a>>;

fn damaged() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

struct Reader<R> {
    stream: R,
    left: usize,
}

impl<R: tokio::io::AsyncBufRead + Send + Unpin> Reader<R> {
    fn spend(&mut self, bytes: usize) -> io::Result<()> {
        self.left = self
            .left
            .checked_sub(bytes)
            .ok_or_else(|| io::Error::from(io::ErrorKind::FileTooLarge))?;
        Ok(())
    }

    async fn line(&mut self) -> io::Result<String> {
        let mut line = Vec::new();
        (&mut self.stream)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await?;
        if line.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        match line.strip_suffix(b"\r\n") {
            Some(text) => {
                self.spend(text.len())?;
                Ok(String::from_utf8_lossy(text).into_owned())
            }
            None => Err(damaged()),
        }
    }

    async fn text(&mut self, length: usize) -> io::Result<Vec<u8>> {
        self.spend(length)?;
        let mut text = Vec::new();
        let expected = u64::try_from(length).map_err(|_| damaged())?;
        (&mut self.stream)
            .take(expected)
            .read_to_end(&mut text)
            .await?;
        if text.len() < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut end = [0; 2];
        self.stream.read_exact(&mut end).await?;
        if end == *b"\r\n" {
            Ok(text)
        } else {
            Err(damaged())
        }
    }

    async fn many(&mut self, count: usize, depth: usize) -> io::Result<Vec<Reply>> {
        let mut items = Vec::new();
        for _ in 0..count {
            self.spend(NESTED)?;
            items.push(self.reply(depth + 1).await?);
        }
        Ok(items)
    }

    async fn pairs(&mut self, count: usize, depth: usize) -> io::Result<Vec<(Reply, Reply)>> {
        let mut pairs = Vec::new();
        for _ in 0..count {
            self.spend(2 * NESTED)?;
            pairs.push((self.reply(depth + 1).await?, self.reply(depth + 1).await?));
        }
        Ok(pairs)
    }

    fn reply(&mut self, depth: usize) -> Reading<'_, Reply> {
        Box::pin(async move {
            if depth > MAX_DEPTH {
                return Err(damaged());
            }
            let line = self.line().await?;
            let (kind, rest) = line.split_at_checked(1).ok_or_else(damaged)?;
            let count = || rest.parse::<usize>().map_err(|_| damaged());
            Ok(match kind {
                "+" => Reply::Status(rest.to_owned()),
                "-" => Reply::Failure(rest.to_owned()),
                ":" => Reply::Integer(rest.parse().map_err(|_| damaged())?),
                "_" => Reply::Null,
                "$" | "*" if rest == "-1" => Reply::Null,
                "#" => Reply::Bool(rest == "t"),
                "," => Reply::Real(rest.parse().map_err(|_| damaged())?),
                "(" => Reply::Number(rest.to_owned()),
                "$" => Reply::Text(self.text(count()?).await?),
                "!" => {
                    let text = self.text(count()?).await?;
                    Reply::Failure(String::from_utf8_lossy(&text).into_owned())
                }
                "=" => {
                    let text = self.text(count()?).await?;
                    Reply::Text(text.get(4..).unwrap_or_default().to_vec())
                }
                "*" | "~" => Reply::List(self.many(count()?, depth).await?),
                "%" => Reply::Map(self.pairs(count()?, depth).await?),
                "|" => {
                    self.pairs(count()?, depth).await?;
                    self.reply(depth + 1).await?
                }
                ">" => {
                    self.many(count()?, depth).await?;
                    self.reply(depth + 1).await?
                }
                _ => return Err(damaged()),
            })
        })
    }
}

fn encode(arguments: &[Vec<u8>], request: &mut Vec<u8>) {
    request.extend_from_slice(format!("*{}\r\n", arguments.len()).as_bytes());
    for argument in arguments {
        request.extend_from_slice(format!("${}\r\n", argument.len()).as_bytes());
        request.extend_from_slice(argument);
        request.extend_from_slice(b"\r\n");
    }
}

pub(crate) type Request = Vec<Vec<u8>>;

pub(crate) fn request<T: AsRef<[u8]>>(arguments: impl IntoIterator<Item = T>) -> Request {
    arguments
        .into_iter()
        .map(|argument| argument.as_ref().to_vec())
        .collect()
}

pub(crate) struct Channel {
    stream: BufReader<Box<dyn Stream>>,
}

impl Channel {
    pub(crate) async fn open(endpoint: &Endpoint) -> Result<Self> {
        Ok(Self {
            stream: BufReader::new(endpoint.stream().await?),
        })
    }

    async fn exchange(&mut self, requests: &[Request]) -> io::Result<Vec<Reply>> {
        let mut bytes = Vec::new();
        for request in requests {
            encode(request, &mut bytes);
        }
        self.stream.write_all(&bytes).await?;
        self.stream.flush().await?;
        let mut replies = Vec::with_capacity(requests.len());
        let mut reader = Reader {
            stream: &mut self.stream,
            left: MAX_REPLY,
        };
        for _ in requests {
            replies.push(reader.reply(0).await?);
        }
        Ok(replies)
    }

    pub(crate) async fn send(
        &mut self,
        endpoint: &Endpoint,
        requests: &[Request],
    ) -> Result<Vec<Reply>> {
        match self.exchange(requests).await {
            Ok(replies) => {
                endpoint.answered();
                Ok(replies)
            }
            Err(error) => Err(match error.kind() {
                io::ErrorKind::InvalidData => endpoint.unreadable(),
                io::ErrorKind::FileTooLarge => DriverError::new(
                    ErrorKind::ResourceLimit,
                    "The reply is larger than 256 MB. Ask for a part of the data.",
                ),
                _ => endpoint.exchange_failure(&error),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn read(bytes: &[u8]) -> io::Result<Reply> {
        let mut reader = Reader {
            stream: BufReader::new(bytes),
            left: MAX_REPLY,
        };
        reader.reply(0).await
    }

    fn text(value: &str) -> Reply {
        Reply::Text(value.as_bytes().to_vec())
    }

    #[tokio::test]
    async fn each_reply_type_of_both_protocol_versions_is_read() {
        for (bytes, reply) in [
            ("+OK\r\n", Reply::Status("OK".into())),
            ("-ERR no\r\n", Reply::Failure("ERR no".into())),
            ("!6\r\nERR no\r\n", Reply::Failure("ERR no".into())),
            (":-7\r\n", Reply::Integer(-7)),
            ("$2\r\na\n\r\n", text("a\n")),
            ("=5\r\ntxt:a\r\n", text("a")),
            ("$-1\r\n", Reply::Null),
            ("*-1\r\n", Reply::Null),
            ("_\r\n", Reply::Null),
            ("#t\r\n", Reply::Bool(true)),
            (",1.5\r\n", Reply::Real(1.5)),
            (
                "(123456789012345678901\r\n",
                Reply::Number("123456789012345678901".into()),
            ),
            (
                "*2\r\n:1\r\n~1\r\n+a\r\n",
                Reply::List(vec![
                    Reply::Integer(1),
                    Reply::List(vec![Reply::Status("a".into())]),
                ]),
            ),
            (
                "%1\r\n+k\r\n:1\r\n",
                Reply::Map(vec![(Reply::Status("k".into()), Reply::Integer(1))]),
            ),
            (">1\r\n+message\r\n:1\r\n", Reply::Integer(1)),
            ("|1\r\n+a\r\n:2\r\n:1\r\n", Reply::Integer(1)),
        ] {
            assert_eq!(read(bytes.as_bytes()).await.unwrap(), reply, "{bytes:?}");
        }
    }

    #[tokio::test]
    async fn a_cut_or_damaged_reply_is_an_error() {
        let whole = b"%1\r\n+k\r\n*2\r\n$3\r\nabc\r\n:1\r\n";
        assert!(read(whole).await.is_ok());
        for end in 0..whole.len() {
            assert!(read(whole.get(..end).unwrap()).await.is_err(), "{end}");
        }
        for bytes in [
            "HTTP/1.1 400\r\n",
            ":x\r\n",
            "$2\r\nabcd\r\n",
            "$-7\r\n",
            "\r\n",
        ] {
            let error = read(bytes.as_bytes()).await.unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{bytes:?}");
        }
        let deep = "*1\r\n".repeat(MAX_DEPTH + 2);
        assert!(read(deep.as_bytes()).await.is_err());
        let error = read(b"$999999999999\r\n").await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }

    #[test]
    fn a_request_is_an_array_of_texts() {
        let mut bytes = Vec::new();
        encode(&request(["SET", "a b", ""]), &mut bytes);
        assert_eq!(bytes, b"*3\r\n$3\r\nSET\r\n$3\r\na b\r\n$0\r\n\r\n");
    }
}
