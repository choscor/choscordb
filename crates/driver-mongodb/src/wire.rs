use crate::error::{NAME, checked};
use bson::Document;
use choscordb_driver_api::{DriverError, ErrorKind, Result};
use choscordb_nosql::{Endpoint, Stream, error::unreadable};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const HEADER: usize = 16;
const OP_MSG: i32 = 2013;
const CHECKSUM: u32 = 1;
const MORE_TO_COME: u32 = 2;
const MAX_MESSAGE: usize = 48_000_000;

pub(crate) struct Channel {
    stream: Box<dyn Stream>,
    next_request: i32,
}

fn request(id: i32, command: &Document) -> Result<Vec<u8>> {
    let body = command.to_vec().map_err(|error| {
        DriverError::new(
            ErrorKind::InvalidInput,
            format!("The statement cannot be sent: {error}"),
        )
    })?;
    let length = HEADER + 5 + body.len();
    let size = i32::try_from(length)
        .ok()
        .filter(|_| length <= MAX_MESSAGE)
        .ok_or_else(|| {
            DriverError::new(
                ErrorKind::ResourceLimit,
                "The statement is larger than MongoDB accepts (48 MB).",
            )
        })?;
    let mut message = Vec::with_capacity(length);
    for word in [size, id, 0, OP_MSG, 0] {
        message.extend_from_slice(&word.to_le_bytes());
    }
    message.push(0);
    message.extend_from_slice(&body);
    Ok(message)
}

fn word(bytes: &[u8], at: usize) -> Option<i32> {
    let bytes = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(i32::from_le_bytes(bytes))
}

fn reply(message: &[u8]) -> Option<Document> {
    let flags = word(message, 0)?.cast_unsigned();
    if flags & MORE_TO_COME != 0 {
        return None;
    }
    let checksum = if flags & CHECKSUM == 0 { 0 } else { 4 };
    let sections = message.get(4..message.len().checked_sub(checksum)?)?;
    let (kind, body) = sections.split_first()?;
    if *kind != 0 {
        return None;
    }
    Document::from_reader(body).ok()
}

impl Channel {
    pub(crate) async fn open(endpoint: &Endpoint) -> Result<Self> {
        Ok(Self {
            stream: endpoint.stream().await?,
            next_request: 1,
        })
    }

    async fn exchange(&mut self, message: &[u8]) -> std::io::Result<Option<Vec<u8>>> {
        self.stream.write_all(message).await?;
        self.stream.flush().await?;
        let mut header = [0; HEADER];
        self.stream.read_exact(&mut header).await?;
        let length = word(&header, 0)
            .and_then(|length| usize::try_from(length).ok())
            .filter(|length| (HEADER..=MAX_MESSAGE + HEADER).contains(length));
        let (Some(length), Some(OP_MSG)) = (length, word(&header, 12)) else {
            return Ok(None);
        };
        let mut body = vec![0; length - HEADER];
        self.stream.read_exact(&mut body).await?;
        Ok(Some(body))
    }

    pub(crate) async fn send(&mut self, endpoint: &Endpoint, command: &Document) -> Result<Answer> {
        let message = request(self.next_request, command)?;
        self.next_request = self.next_request.wrapping_add(1);
        let body = match self.exchange(&message).await {
            Ok(Some(body)) => body,
            Ok(None) => return Ok(Answer::Broken(unreadable(NAME))),
            Err(error) => return Ok(Answer::Broken(endpoint.exchange_failure(&error))),
        };
        match reply(&body) {
            Some(document) => {
                endpoint.answered();
                Ok(Answer::Reply(checked(document)))
            }
            None => Ok(Answer::Broken(unreadable(NAME))),
        }
    }
}

pub(crate) enum Answer {
    Reply(Result<Document>),
    Broken(DriverError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use bson::doc;

    #[test]
    fn messages_round_trip_and_damaged_replies_are_refused() {
        let command = doc! { "ping": 1, "$db": "admin" };
        let message = request(7, &command).unwrap();
        assert_eq!(word(&message, 0), i32::try_from(message.len()).ok());
        assert_eq!(word(&message, 4), Some(7));
        assert_eq!(word(&message, 12), Some(OP_MSG));
        let body = message.get(HEADER..).unwrap();
        assert_eq!(reply(body), Some(command));
        for end in 0..body.len() {
            assert_eq!(reply(body.get(..end).unwrap()), None);
        }
    }
}
