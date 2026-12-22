use super::{Packet, Protocol};
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt};

const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const TDS_HEADER_BYTES: usize = 8;
const TDS_PAYLOAD_BYTES: usize = 4096 - TDS_HEADER_BYTES;
const TDS_LOGIN: u8 = 0x10;
const TDS_PRELOGIN: u8 = 0x12;
const TDS_ENCRYPTION_NOT_SUPPORTED: u8 = 2;
const MYSQL_CLOSE_STATEMENT: u8 = 0x19;

pub(super) const GREETING: &str = "greeting";

pub(super) struct Request {
    pub(super) name: String,
    pub(super) raw: Vec<u8>,
    pub(super) answered: bool,
    sequence: u8,
}

fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

async fn body(
    input: &mut (impl AsyncRead + Unpin),
    raw: &mut Vec<u8>,
    size: usize,
) -> io::Result<Vec<u8>> {
    if size > MAX_REQUEST_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes).await?;
    raw.extend_from_slice(&bytes);
    Ok(bytes)
}

impl Protocol {
    pub(super) fn greets_first(self) -> bool {
        self == Self::Mysql
    }

    pub(super) async fn read(
        self,
        input: &mut (impl AsyncRead + Unpin),
        first: bool,
    ) -> io::Result<Request> {
        match self {
            Self::Postgres => postgres_request(input, first).await,
            Self::Mysql => mysql_request(input, first).await,
            Self::Tds => tds_request(input).await,
        }
    }

    pub(super) fn greeting(self) -> Request {
        Request {
            name: GREETING.into(),
            raw: Vec::new(),
            answered: true,
            sequence: 0,
        }
    }

    pub(super) fn encode(self, request: &Request, packets: &[Packet]) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Self::Postgres => {
                for Packet(bytes) in packets {
                    if let Some((tag, body)) = bytes.split_first() {
                        out.push(*tag);
                        out.extend((body.len() as u32 + 4).to_be_bytes());
                        out.extend_from_slice(body);
                    }
                }
            }
            Self::Mysql => {
                for (index, Packet(bytes)) in packets.iter().enumerate() {
                    out.extend((bytes.len() as u32).to_le_bytes().iter().take(3));
                    out.push(request.sequence.wrapping_add(index as u8));
                    out.extend_from_slice(bytes);
                }
            }
            Self::Tds => {
                let payload: Vec<u8> = packets.iter().flat_map(|packet| packet.0.clone()).collect();
                let count = payload.len().div_ceil(TDS_PAYLOAD_BYTES);
                for (index, part) in payload.chunks(TDS_PAYLOAD_BYTES).enumerate() {
                    out.extend([4, u8::from(index + 1 == count)]);
                    out.extend(((part.len() + TDS_HEADER_BYTES) as u16).to_be_bytes());
                    out.extend([0, 0, (index as u8).wrapping_add(1), 0]);
                    out.extend_from_slice(part);
                }
            }
        }
        out
    }

    pub(super) fn failure(self) -> Vec<Packet> {
        let packets: &[&[u8]] = match self {
            Self::Postgres => &[b"ESERROR\0C42P01\0Mno recorded reply\0\0", b"ZI"],
            Self::Mysql => &[b"\xff\x7a\x04#42S02no recorded reply"],
            Self::Tds => &[
                b"\xaa\x12\0\xd0\0\0\0\x01\x10\x02\0n\0o\0\0\0\x01\0\0\0",
                b"\xfd\x02\0\0\0\0\0\0\0\0\0\0\0",
            ],
        };
        packets.iter().map(|bytes| Packet(bytes.to_vec())).collect()
    }
}

async fn postgres_request(
    input: &mut (impl AsyncRead + Unpin),
    first: bool,
) -> io::Result<Request> {
    let mut raw = Vec::new();
    let mut statements = Vec::new();
    let name = if first {
        let length = body(input, &mut raw, 4).await?;
        let length = u32::from_be_bytes(length.try_into().unwrap_or_default());
        body(input, &mut raw, (length as usize).saturating_sub(4)).await?;
        "startup".into()
    } else {
        loop {
            let tag = body(input, &mut raw, 1).await?;
            let length = body(input, &mut raw, 4).await?;
            let length = u32::from_be_bytes(length.try_into().unwrap_or_default());
            let message = body(input, &mut raw, (length as usize).saturating_sub(4)).await?;
            match tag.as_slice() {
                b"X" => return Err(io::ErrorKind::ConnectionAborted.into()),
                b"P" => statements.extend(
                    message
                        .splitn(2, |byte| *byte == 0)
                        .last()
                        .map(<[u8]>::to_vec),
                ),
                b"Q" => statements.push(message),
                _ => {}
            }
            if matches!(tag.as_slice(), b"S" | b"H" | b"Q") {
                break if statements.is_empty() {
                    "execute".into()
                } else {
                    fingerprint(&statements.concat())
                };
            }
        }
    };
    Ok(Request {
        name,
        raw,
        answered: true,
        sequence: 0,
    })
}

async fn mysql_request(input: &mut (impl AsyncRead + Unpin), first: bool) -> io::Result<Request> {
    let mut raw = Vec::new();
    let header = body(input, &mut raw, 4).await?;
    let [a, b, c, sequence] = header.try_into().unwrap_or_default();
    let message = body(input, &mut raw, u32::from_le_bytes([a, b, c, 0]) as usize).await?;
    Ok(Request {
        name: if first {
            "login".into()
        } else {
            fingerprint(&message)
        },
        raw,
        answered: message.first() != Some(&MYSQL_CLOSE_STATEMENT),
        sequence: sequence.wrapping_add(1),
    })
}

async fn tds_request(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Request> {
    let mut raw = Vec::new();
    let mut message = Vec::new();
    loop {
        let header = body(input, &mut raw, TDS_HEADER_BYTES).await?;
        let [kind, status, high, low, ..] = header.try_into().unwrap_or([0_u8; 8]);
        let length = usize::from(u16::from_be_bytes([high, low]));
        let size = length.saturating_sub(TDS_HEADER_BYTES);
        message.extend(body(input, &mut raw, size).await?);
        if message.len() > MAX_REQUEST_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if status & 1 == 0 {
            continue;
        }
        let name = match kind {
            TDS_PRELOGIN => {
                refuse_encryption(&mut raw);
                "prelogin".into()
            }
            TDS_LOGIN => "login".into(),
            _ => fingerprint(&message),
        };
        return Ok(Request {
            name,
            raw,
            answered: true,
            sequence: 0,
        });
    }
}

fn refuse_encryption(raw: &mut [u8]) {
    const ENCRYPTION: u8 = 1;
    let Some(options) = raw.get_mut(TDS_HEADER_BYTES..) else {
        return;
    };
    let offset = options
        .chunks_exact(5)
        .take_while(|option| option.first() != Some(&0xff))
        .find_map(|option| match option {
            [ENCRYPTION, high, low, ..] => Some(u16::from_be_bytes([*high, *low])),
            _ => None,
        });
    if let Some(setting) = offset.and_then(|offset| options.get_mut(usize::from(offset))) {
        *setting = TDS_ENCRYPTION_NOT_SUPPORTED;
    }
}

pub(super) fn packets(protocol: Protocol, mut raw: &[u8]) -> Vec<Packet> {
    let mut found = Vec::new();
    loop {
        let (skipped, size) = match (protocol, raw) {
            (Protocol::Postgres, [_, a, b, c, d, ..]) => (
                5,
                (u32::from_be_bytes([*a, *b, *c, *d]) as usize).saturating_sub(4),
            ),
            (Protocol::Mysql, [a, b, c, _, ..]) => {
                (4, u32::from_le_bytes([*a, *b, *c, 0]) as usize)
            }
            (Protocol::Tds, [_, _, high, low, ..]) => (
                TDS_HEADER_BYTES,
                usize::from(u16::from_be_bytes([*high, *low])).saturating_sub(TDS_HEADER_BYTES),
            ),
            _ => return found,
        };
        let Some(payload) = raw.get(skipped..skipped + size) else {
            return found;
        };
        let tag = raw.iter().take(usize::from(protocol == Protocol::Postgres));
        let packet = tag.chain(payload).copied();
        match found.last_mut() {
            Some(Packet(bytes)) if protocol == Protocol::Tds => bytes.extend(packet),
            _ => found.push(Packet(packet.collect())),
        }
        raw = raw.get(skipped + size..).unwrap_or_default();
    }
}
