use crate::kind::{Kind, value};
use choscordb_driver_api::{Column, DriverError, ErrorKind, Result, Row, Value};
use choscordb_nosql::{Endpoint, Stream};
use std::io;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};

const VERSION: u8 = 4;
const RESPONSE: u8 = 0x80;
const HEADER: usize = 9;
const MAX_FRAME: usize = 256 * 1024 * 1024;
const TRACED: u8 = 0x02;
const PAYLOAD: u8 = 0x04;
const WARNED: u8 = 0x08;

pub(crate) mod request {
    pub(crate) const STARTUP: u8 = 0x01;
    pub(crate) const OPTIONS: u8 = 0x05;
    pub(crate) const QUERY: u8 = 0x07;
    pub(crate) const PREPARE: u8 = 0x09;
    pub(crate) const EXECUTE: u8 = 0x0A;
    pub(crate) const AUTH_RESPONSE: u8 = 0x0F;
}

const ERROR: u8 = 0x00;
const READY: u8 = 0x02;
const AUTHENTICATE: u8 = 0x03;
const SUPPORTED: u8 = 0x06;
const RESULT: u8 = 0x08;
const AUTH_SUCCESS: u8 = 0x10;

pub(crate) fn damaged() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(crate) struct Bytes<'a>(pub(crate) &'a [u8]);

impl<'a> Bytes<'a> {
    pub(crate) fn take(&mut self, count: usize) -> io::Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or_else(damaged)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| damaged())
    }

    pub(crate) fn byte(&mut self) -> io::Result<u8> {
        self.array::<1>().map(|[byte]| byte)
    }

    pub(crate) fn short(&mut self) -> io::Result<u16> {
        self.array().map(u16::from_be_bytes)
    }

    pub(crate) fn int(&mut self) -> io::Result<i32> {
        self.array().map(i32::from_be_bytes)
    }

    pub(crate) fn count(&mut self) -> io::Result<usize> {
        usize::try_from(self.int()?).map_err(|_| damaged())
    }

    pub(crate) fn string(&mut self) -> io::Result<String> {
        let length = usize::from(self.short()?);
        self.text(length)
    }

    pub(crate) fn text(&mut self, length: usize) -> io::Result<String> {
        String::from_utf8(self.take(length)?.to_vec()).map_err(|_| damaged())
    }

    pub(crate) fn value(&mut self) -> io::Result<Option<&'a [u8]>> {
        match self.int()? {
            ..0 => Ok(None),
            length => self.take(length as usize).map(Some),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cells {
    Shown,
    Raw,
}

impl Cells {
    fn read(self, kind: &Kind, raw: &[u8]) -> io::Result<Value> {
        match self {
            Self::Shown => value(kind, raw),
            Self::Raw => Ok(Value::Binary(raw.to_vec())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResultColumn {
    pub(crate) table: Option<(String, String)>,
    pub(crate) name: String,
    pub(crate) kind: Kind,
}

impl ResultColumn {
    pub(crate) fn shown(&self) -> Column {
        Column {
            name: self.name.clone(),
            database_type: self.kind.to_string(),
            precision: None,
            scale: None,
            timezone: None,
            nullable: None,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Rows {
    pub(crate) columns: Vec<ResultColumn>,
    pub(crate) rows: Vec<Row>,
    pub(crate) next: Option<Vec<u8>>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Answer {
    Failure { code: i32, message: String },
    Ready,
    Authenticate,
    Signed,
    Supported,
    Done,
    Rows(Rows),
    Keyspace(String),
    Prepared(Vec<u8>, Vec<ResultColumn>),
}

struct Metadata {
    columns: Vec<ResultColumn>,
    next: Option<Vec<u8>>,
}

fn metadata(bytes: &mut Bytes<'_>, prepared: bool) -> io::Result<Metadata> {
    const GLOBAL: i32 = 0x01;
    const MORE: i32 = 0x02;
    const NAMELESS: i32 = 0x04;
    let flags = bytes.int()?;
    let count = bytes.count()?;
    if prepared {
        for _ in 0..bytes.count()? {
            bytes.short()?;
        }
    }
    let next = if flags & MORE == 0 {
        None
    } else {
        bytes.value()?.map(<[u8]>::to_vec)
    };
    let mut columns = Vec::new();
    if flags & NAMELESS != 0 {
        return Ok(Metadata { columns, next });
    }
    let shared = if flags & GLOBAL != 0 && count > 0 {
        Some((bytes.string()?, bytes.string()?))
    } else {
        None
    };
    for _ in 0..count {
        let table = match &shared {
            Some(table) => table.clone(),
            None => (bytes.string()?, bytes.string()?),
        };
        columns.push(ResultColumn {
            table: Some(table),
            name: bytes.string()?,
            kind: Kind::read(bytes, 0)?,
        });
    }
    Ok(Metadata { columns, next })
}

fn rows(bytes: &mut Bytes<'_>, cells: Cells) -> io::Result<Rows> {
    let Metadata { columns, next } = metadata(bytes, false)?;
    let count = bytes.count()?;
    let mut rows = Vec::new();
    for _ in 0..count {
        let mut row = Vec::with_capacity(columns.len());
        for column in &columns {
            row.push(match bytes.value()? {
                Some(raw) => cells.read(&column.kind, raw)?,
                None => Value::Null,
            });
        }
        rows.push(row);
    }
    Ok(Rows {
        columns,
        rows,
        next,
    })
}

fn result(bytes: &mut Bytes<'_>, cells: Cells) -> io::Result<Answer> {
    Ok(match bytes.int()? {
        2 => Answer::Rows(rows(bytes, cells)?),
        3 => Answer::Keyspace(bytes.string()?),
        4 => {
            let length = usize::from(bytes.short()?);
            let id = bytes.take(length)?.to_vec();
            metadata(bytes, true)?;
            Answer::Prepared(id, metadata(bytes, false)?.columns)
        }
        _ => Answer::Done,
    })
}

fn answer(opcode: u8, flags: u8, body: &[u8], cells: Cells) -> io::Result<(Answer, Vec<String>)> {
    let mut bytes = Bytes(body);
    if flags & TRACED != 0 {
        bytes.take(16)?;
    }
    let mut warnings = Vec::new();
    if flags & WARNED != 0 {
        for _ in 0..bytes.short()? {
            warnings.push(bytes.string()?);
        }
    }
    if flags & PAYLOAD != 0 {
        for _ in 0..bytes.short()? {
            bytes.string()?;
            bytes.value()?;
        }
    }
    let answer = match opcode {
        ERROR => Answer::Failure {
            code: bytes.int()?,
            message: bytes.string()?,
        },
        READY => Answer::Ready,
        AUTHENTICATE => Answer::Authenticate,
        AUTH_SUCCESS => Answer::Signed,
        SUPPORTED => Answer::Supported,
        RESULT => result(&mut bytes, cells)?,
        _ => return Err(damaged()),
    };
    Ok((answer, warnings))
}

pub(crate) fn short_text(text: &str, into: &mut Vec<u8>) {
    into.extend((text.len() as u16).to_be_bytes());
    into.extend(text.as_bytes());
}

pub(crate) fn long_text(text: &[u8], into: &mut Vec<u8>) {
    into.extend((text.len() as u32).to_be_bytes());
    into.extend(text);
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

    async fn write(&mut self, stream: u16, opcode: u8, body: &[u8]) -> io::Result<()> {
        let [high, low] = stream.to_be_bytes();
        let mut frame = vec![VERSION, 0, high, low, opcode];
        long_text(body, &mut frame);
        self.stream.write_all(&frame).await
    }

    async fn read(&mut self, cells: Cells) -> io::Result<(Answer, Vec<String>)> {
        let mut header = [0; HEADER];
        self.stream.read_exact(&mut header).await?;
        let [version, flags, _, _, opcode, length @ ..] = header;
        if version & RESPONSE == 0 {
            return Err(damaged());
        }
        let length = u32::from_be_bytes(length) as usize;
        if length > MAX_FRAME {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let mut body = Vec::new();
        (&mut self.stream)
            .take(length as u64)
            .read_to_end(&mut body)
            .await?;
        if body.len() < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        answer(opcode, flags, &body, cells)
    }

    async fn exchange(
        &mut self,
        opcode: u8,
        body: &[u8],
        cells: Cells,
    ) -> io::Result<(Answer, Vec<String>)> {
        self.write(0, opcode, body).await?;
        self.stream.flush().await?;
        self.read(cells).await
    }

    async fn exchange_all(&mut self, opcode: u8, bodies: &[Vec<u8>]) -> io::Result<Vec<Answer>> {
        for (stream, body) in (0..).zip(bodies) {
            self.write(stream, opcode, body).await?;
        }
        self.stream.flush().await?;
        let mut answers = Vec::with_capacity(bodies.len());
        for _ in bodies {
            answers.push(self.read(Cells::Shown).await?.0);
        }
        Ok(answers)
    }

    pub(crate) async fn send(
        &mut self,
        endpoint: &Endpoint,
        (opcode, body): (u8, &[u8]),
        cells: Cells,
    ) -> Result<(Answer, Vec<String>)> {
        let answer = self.exchange(opcode, body, cells).await;
        reported(endpoint, answer)
    }

    pub(crate) async fn send_all(
        &mut self,
        endpoint: &Endpoint,
        opcode: u8,
        bodies: &[Vec<u8>],
    ) -> Result<Vec<Answer>> {
        let answers = self.exchange_all(opcode, bodies).await;
        reported(endpoint, answers)
    }
}

fn reported<T>(endpoint: &Endpoint, answer: io::Result<T>) -> Result<T> {
    if answer.is_ok() {
        endpoint.answered();
    }
    answer.map_err(|error| match error.kind() {
        io::ErrorKind::InvalidData => endpoint.unreadable(),
        io::ErrorKind::FileTooLarge => DriverError::new(
            ErrorKind::ResourceLimit,
            "The reply is larger than 256 MB. Ask for a part of the data.",
        ),
        _ => endpoint.exchange_failure(&error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    #[test]
    fn a_page_of_rows_gives_the_columns_and_the_next_page() {
        let body = words(&[
            &[0, 0, 0, 2],
            &[0, 0, 0, 3],
            &[0, 0, 0, 2],
            &[0, 0, 0, 2, 7, 9],
            &[0, 4, b's', b'h', b'o', b'p', 0, 1, b't'],
            &[0, 2, b'i', b'd', 0, 9],
            &[0, 4, b't', b'a', b'g', b's', 0, 0x22, 0, 0x0D],
            &[0, 0, 0, 1],
            &[0, 0, 0, 4, 0, 0, 0, 5],
            &[0xFF, 0xFF, 0xFF, 0xFF],
        ]);
        let (found, warnings) = answer(RESULT, 0, &body, Cells::Shown).unwrap();
        assert!(warnings.is_empty());
        let Answer::Rows(found) = found else {
            panic!("rows");
        };
        assert_eq!(found.next, Some(vec![7, 9]));
        assert_eq!(found.rows, [[Value::Integer(5), Value::Null]]);
        let shown: Vec<_> = found.columns.iter().map(ResultColumn::shown).collect();
        assert_eq!(shown[1].name, "tags");
        assert_eq!(shown[1].database_type, "set<text>");
        assert_eq!(found.columns[0].table, Some(("shop".into(), "t".into())));
    }

    #[test]
    fn a_cut_answer_is_an_error_and_not_a_short_result() {
        let body = words(&[&[0, 0, 0, 2], &[0, 0, 0, 1], &[0x7F, 0xFF, 0xFF, 0xFF]]);
        assert_eq!(
            answer(RESULT, 0, &body, Cells::Shown).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(answer(0x55, 0, &[], Cells::Shown).is_err());
    }

    #[test]
    fn warnings_come_before_the_answer() {
        let body = words(&[&[0, 1, 0, 2, b'h', b'i'], &[0, 0, 0, 1]]);
        assert_eq!(
            answer(RESULT, WARNED, &body, Cells::Shown).unwrap(),
            (Answer::Done, vec!["hi".to_owned()])
        );
    }
}
