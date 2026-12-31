use crate::frame::{Bytes, damaged};
use choscordb_driver_api::Value;
use num_bigint::BigInt;
use std::{fmt, io, net::IpAddr};
use time::{Date, Duration, OffsetDateTime};

const MAX_NESTING: usize = 32;
const MARSHAL: &str = "org.apache.cassandra.db.marshal.";
const EPOCH_DAY: i64 = 1 << 31;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Ascii,
    Bigint,
    Blob,
    Boolean,
    Counter,
    Decimal,
    Double,
    Float,
    Int,
    Timestamp,
    Uuid,
    Text,
    Varint,
    Timeuuid,
    Inet,
    Date,
    Time,
    Smallint,
    Tinyint,
    Duration,
    List(Box<Self>),
    Set(Box<Self>),
    Map(Box<Self>, Box<Self>),
    Udt(String, Vec<(String, Self)>),
    Tuple(Vec<Self>),
    Vector(Box<Self>, usize),
    Custom(String),
}

const SIMPLE: [(u16, &str, &str, Kind); 21] = [
    (0x01, "ascii", "AsciiType", Kind::Ascii),
    (0x02, "bigint", "LongType", Kind::Bigint),
    (0x03, "blob", "BytesType", Kind::Blob),
    (0x04, "boolean", "BooleanType", Kind::Boolean),
    (0x05, "counter", "CounterColumnType", Kind::Counter),
    (0x06, "decimal", "DecimalType", Kind::Decimal),
    (0x07, "double", "DoubleType", Kind::Double),
    (0x08, "float", "FloatType", Kind::Float),
    (0x09, "int", "Int32Type", Kind::Int),
    (0x0A, "text", "", Kind::Text),
    (0x0B, "timestamp", "TimestampType", Kind::Timestamp),
    (0x0C, "uuid", "UUIDType", Kind::Uuid),
    (0x0D, "text", "UTF8Type", Kind::Text),
    (0x0E, "varint", "IntegerType", Kind::Varint),
    (0x0F, "timeuuid", "TimeUUIDType", Kind::Timeuuid),
    (0x10, "inet", "InetAddressType", Kind::Inet),
    (0x11, "date", "SimpleDateType", Kind::Date),
    (0x12, "time", "TimeType", Kind::Time),
    (0x13, "smallint", "ShortType", Kind::Smallint),
    (0x14, "tinyint", "ByteType", Kind::Tinyint),
    (0x15, "duration", "DurationType", Kind::Duration),
];

fn simple(matches: impl Fn(&(u16, &str, &str, Kind)) -> bool) -> Option<Kind> {
    SIMPLE
        .iter()
        .find(|entry| matches(entry))
        .map(|(_, _, _, kind)| kind.clone())
}

fn class(name: &str) -> Option<Kind> {
    let name = name.trim();
    let name = name.strip_prefix(MARSHAL).unwrap_or(name);
    if let Some(inner) = name
        .strip_prefix("VectorType(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let (element, size) = inner.rsplit_once(',')?;
        return Some(Kind::Vector(
            Box::new(class(element)?),
            size.trim().parse().ok()?,
        ));
    }
    simple(|(_, _, class, _)| *class == name)
}

impl Kind {
    pub(crate) fn read(bytes: &mut Bytes<'_>, nesting: usize) -> io::Result<Self> {
        if nesting > MAX_NESTING {
            return Err(damaged());
        }
        let inner = |bytes: &mut Bytes<'_>| Self::read(bytes, nesting + 1).map(Box::new);
        Ok(match bytes.short()? {
            0x00 => {
                let name = bytes.string()?;
                class(&name).unwrap_or(Self::Custom(name))
            }
            0x20 => Self::List(inner(bytes)?),
            0x21 => Self::Map(inner(bytes)?, inner(bytes)?),
            0x22 => Self::Set(inner(bytes)?),
            0x30 => {
                bytes.string()?;
                let name = bytes.string()?;
                let mut fields = Vec::new();
                for _ in 0..bytes.short()? {
                    fields.push((bytes.string()?, Self::read(bytes, nesting + 1)?));
                }
                Self::Udt(name, fields)
            }
            0x31 => {
                let mut items = Vec::new();
                for _ in 0..bytes.short()? {
                    items.push(Self::read(bytes, nesting + 1)?);
                }
                Self::Tuple(items)
            }
            id => simple(|(number, ..)| *number == id).ok_or_else(damaged)?,
        })
    }

    fn fixed_size(&self) -> Option<usize> {
        Some(match self {
            Self::Boolean => 1,
            Self::Int | Self::Float => 4,
            Self::Bigint | Self::Double | Self::Timestamp => 8,
            Self::Uuid | Self::Timeuuid => 16,
            Self::Vector(element, size) => element.fixed_size()? * size,
            _ => return None,
        })
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::List(item) => write!(f, "list<{item}>"),
            Self::Set(item) => write!(f, "set<{item}>"),
            Self::Map(key, item) => write!(f, "map<{key}, {item}>"),
            Self::Vector(item, size) => write!(f, "vector<{item}, {size}>"),
            Self::Udt(name, _) | Self::Custom(name) => f.write_str(name),
            Self::Tuple(items) => {
                let items: Vec<_> = items.iter().map(Self::to_string).collect();
                write!(f, "tuple<{}>", items.join(", "))
            }
            simple => {
                let name = SIMPLE.iter().find(|(_, _, _, kind)| kind == simple);
                f.write_str(name.map_or("unknown", |(_, name, _, _)| name))
            }
        }
    }
}

fn fixed<const N: usize>(raw: &[u8]) -> io::Result<[u8; N]> {
    raw.try_into().map_err(|_| damaged())
}

fn decimal(raw: &[u8]) -> io::Result<String> {
    let mut bytes = Bytes(raw);
    let scale = i64::from(bytes.int()?);
    let number = BigInt::from_signed_bytes_be(bytes.0);
    let text = number.to_string();
    if scale == 0 {
        return Ok(text);
    }
    let (sign, digits) = text
        .strip_prefix('-')
        .map_or(("", &*text), |rest| ("-", rest));
    let shown = usize::try_from(scale).ok().filter(|scale| *scale <= 100);
    let Some(scale) = shown else {
        return Ok(format!("{sign}{digits}E{}", -scale));
    };
    let digits = format!("{digits:0>width$}", width = scale + 1);
    let (whole, fraction) = digits.split_at(digits.len() - scale);
    Ok(format!("{sign}{whole}.{fraction}"))
}

fn day(days: i64) -> Option<Date> {
    OffsetDateTime::UNIX_EPOCH
        .date()
        .checked_add(Duration::days(days))
}

fn clock(nanoseconds: i64) -> io::Result<String> {
    let seconds = nanoseconds.div_euclid(1_000_000_000);
    if !(0..86_400).contains(&seconds) {
        return Err(damaged());
    }
    Ok(format!(
        "{:02}:{:02}:{:02}.{:09}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        nanoseconds.rem_euclid(1_000_000_000)
    ))
}

fn timestamp(milliseconds: i64) -> io::Result<Option<String>> {
    let days = milliseconds.div_euclid(86_400_000);
    let Some(date) = day(days) else {
        return Ok(None);
    };
    let time = clock(milliseconds.rem_euclid(86_400_000) * 1_000_000)?;
    let time = time.get(..12).ok_or_else(damaged)?;
    Ok(Some(format!("{date} {time}+0000")))
}

fn uuid(raw: &[u8]) -> io::Result<String> {
    let number = u128::from_be_bytes(fixed(raw)?);
    let digits = format!("{number:032x}");
    let mut text = String::with_capacity(36);
    for (index, digit) in digits.char_indices() {
        if matches!(index, 8 | 12 | 16 | 20) {
            text.push('-');
        }
        text.push(digit);
    }
    Ok(text)
}

fn unsigned_vint(bytes: &mut Bytes<'_>) -> io::Result<u64> {
    let first = bytes.byte()?;
    let extra = first.leading_ones();
    let mut number = if extra >= 8 {
        0
    } else {
        u64::from(first) & (0xFF >> extra)
    };
    for _ in 0..extra {
        number = number << 8 | u64::from(bytes.byte()?);
    }
    Ok(number)
}

fn signed_vint(bytes: &mut Bytes<'_>) -> io::Result<i64> {
    let number = unsigned_vint(bytes)?;
    Ok((number >> 1) as i64 ^ -((number & 1) as i64))
}

fn duration(raw: &[u8]) -> io::Result<String> {
    let mut bytes = Bytes(raw);
    let months = signed_vint(&mut bytes)?;
    let days = signed_vint(&mut bytes)?;
    let nanoseconds = signed_vint(&mut bytes)?;
    let negative = months < 0 || days < 0 || nanoseconds < 0;
    let mut left = nanoseconds.unsigned_abs();
    let mut parts = vec![
        (months.unsigned_abs() / 12, "y"),
        (months.unsigned_abs() % 12, "mo"),
        (days.unsigned_abs(), "d"),
    ];
    for (size, unit) in [
        (3_600_000_000_000, "h"),
        (60_000_000_000, "m"),
        (1_000_000_000, "s"),
        (1_000_000, "ms"),
        (1_000, "us"),
        (1, "ns"),
    ] {
        parts.push((left / size, unit));
        left %= size;
    }
    let shown: String = parts
        .iter()
        .filter(|(count, _)| *count != 0)
        .map(|(count, unit)| format!("{count}{unit}"))
        .collect();
    Ok(match shown.as_str() {
        "" => "0s".into(),
        shown if negative => format!("-{shown}"),
        shown => shown.into(),
    })
}

fn inet(raw: &[u8]) -> io::Result<String> {
    let address = match raw.len() {
        4 => IpAddr::from(fixed::<4>(raw)?),
        _ => IpAddr::from(fixed::<16>(raw)?),
    };
    Ok(address.to_string())
}

fn integer(kind: &Kind, raw: &[u8]) -> io::Result<i64> {
    Ok(match kind {
        Kind::Tinyint => i64::from(i8::from_be_bytes(fixed(raw)?)),
        Kind::Smallint => i64::from(i16::from_be_bytes(fixed(raw)?)),
        Kind::Int => i64::from(i32::from_be_bytes(fixed(raw)?)),
        _ => i64::from_be_bytes(fixed(raw)?),
    })
}

fn real(kind: &Kind, raw: &[u8]) -> io::Result<f64> {
    if *kind == Kind::Double {
        return fixed(raw).map(f64::from_be_bytes);
    }
    let number = f32::from_be_bytes(fixed(raw)?);
    number.to_string().parse().map_err(|_| damaged())
}

pub(crate) fn is_simple(name: &str) -> bool {
    name == "varchar" || SIMPLE.iter().any(|(_, known, _, _)| *known == name)
}

pub(crate) fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn hexadecimal(raw: &[u8]) -> String {
    raw.iter().fold("0x".to_owned(), |mut text, byte| {
        for digit in [byte >> 4, byte & 0x0F] {
            text.push(char::from_digit(digit.into(), 16).unwrap_or('0'));
        }
        text
    })
}

fn json_text(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

fn json(kind: &Kind, raw: Option<&[u8]>) -> io::Result<String> {
    let Some(raw) = raw else {
        return Ok("null".into());
    };
    Ok(match value(kind, raw)? {
        Value::Bool(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) if value.is_nan() => json_text("NaN"),
        Value::Real(value) if value.is_infinite() => {
            json_text(if value > 0.0 { "Infinity" } else { "-Infinity" })
        }
        Value::Real(value) => value.to_string(),
        Value::Decimal(text) | Value::Json(text) => text,
        Value::Text(text)
        | Value::Uuid(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::FallbackText { text, .. } => json_text(&text),
        Value::Binary(raw) => json_text(&hexadecimal(&raw)),
        _ => "null".into(),
    })
}

fn json_key(kind: &Kind, raw: Option<&[u8]>) -> io::Result<String> {
    let text = json(kind, raw)?;
    Ok(if text.starts_with('"') {
        text
    } else {
        json_text(&text)
    })
}

fn items(raw: &[u8], item: &Kind) -> io::Result<String> {
    let mut bytes = Bytes(raw);
    let mut found = Vec::new();
    for _ in 0..bytes.count()? {
        found.push(json(item, bytes.value()?)?);
    }
    Ok(format!("[{}]", found.join(", ")))
}

fn entries(raw: &[u8], key: &Kind, item: &Kind) -> io::Result<String> {
    let mut bytes = Bytes(raw);
    let mut found = Vec::new();
    for _ in 0..bytes.count()? {
        let key = json_key(key, bytes.value()?)?;
        found.push(format!("{key}: {}", json(item, bytes.value()?)?));
    }
    Ok(format!("{{{}}}", found.join(", ")))
}

fn fields<'a>(raw: &[u8], kinds: impl Iterator<Item = &'a Kind>) -> io::Result<Vec<String>> {
    let mut bytes = Bytes(raw);
    kinds
        .map(|kind| {
            let raw = if bytes.0.is_empty() {
                None
            } else {
                bytes.value()?
            };
            json(kind, raw)
        })
        .collect()
}

fn vector(raw: &[u8], element: &Kind, size: usize) -> io::Result<String> {
    let mut bytes = Bytes(raw);
    let mut found = Vec::new();
    for _ in 0..size {
        let length = match element.fixed_size() {
            Some(length) => length,
            None => usize::try_from(unsigned_vint(&mut bytes)?).map_err(|_| damaged())?,
        };
        found.push(json(element, Some(bytes.take(length)?))?);
    }
    Ok(format!("[{}]", found.join(", ")))
}

fn field_name(name: &str) -> String {
    if name.chars().any(char::is_uppercase) {
        json_text(&format!("\"{name}\""))
    } else {
        json_text(name)
    }
}

fn composite(kind: &Kind, raw: &[u8]) -> io::Result<Option<String>> {
    Ok(Some(match kind {
        Kind::List(item) | Kind::Set(item) => items(raw, item)?,
        Kind::Map(key, item) => entries(raw, key, item)?,
        Kind::Vector(item, size) => vector(raw, item, *size)?,
        Kind::Tuple(kinds) => format!("[{}]", fields(raw, kinds.iter())?.join(", ")),
        Kind::Udt(_, kinds) => {
            let values = fields(raw, kinds.iter().map(|(_, kind)| kind))?;
            let named: Vec<_> = kinds
                .iter()
                .zip(values)
                .map(|((name, _), value)| format!("{}: {value}", field_name(name)))
                .collect();
            format!("{{{}}}", named.join(", "))
        }
        _ => return Ok(None),
    }))
}

pub(crate) fn value(kind: &Kind, raw: &[u8]) -> io::Result<Value> {
    let shown = |text: String| Value::FallbackText {
        text,
        database_type: kind.to_string(),
    };
    if let Some(text) = composite(kind, raw)? {
        return Ok(Value::Json(text));
    }
    let empty_text = matches!(kind, Kind::Ascii | Kind::Text | Kind::Blob);
    if raw.is_empty() && !empty_text {
        return Ok(shown(String::new()));
    }
    Ok(match kind {
        Kind::Ascii | Kind::Text => {
            Value::Text(String::from_utf8(raw.to_vec()).map_err(|_| damaged())?)
        }
        Kind::Tinyint | Kind::Smallint | Kind::Int | Kind::Bigint | Kind::Counter => {
            Value::Integer(integer(kind, raw)?)
        }
        Kind::Float | Kind::Double => Value::Real(real(kind, raw)?),
        Kind::Boolean => Value::Bool(raw != [0]),
        Kind::Decimal => Value::Decimal(decimal(raw)?),
        Kind::Varint => Value::Decimal(BigInt::from_signed_bytes_be(raw).to_string()),
        Kind::Uuid | Kind::Timeuuid => Value::Uuid(uuid(raw)?),
        Kind::Timestamp => {
            let milliseconds = i64::from_be_bytes(fixed(raw)?);
            timestamp(milliseconds)?
                .map_or_else(|| shown(milliseconds.to_string()), Value::Timestamp)
        }
        Kind::Date => {
            let days = i64::from(u32::from_be_bytes(fixed(raw)?)) - EPOCH_DAY;
            day(days).map_or_else(
                || shown(days.to_string()),
                |date| Value::Date(date.to_string()),
            )
        }
        Kind::Time => Value::Time(clock(i64::from_be_bytes(fixed(raw)?))?),
        Kind::Duration => Value::Text(duration(raw)?),
        Kind::Inet => Value::Text(inet(raw)?),
        _ => Value::Binary(raw.to_vec()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(kind: &Kind, raw: &[u8]) -> String {
        json(kind, Some(raw)).unwrap()
    }

    #[test]
    fn a_decimal_keeps_each_digit() {
        assert_eq!(decimal(&[0, 0, 0, 2, 0x04, 0xD2]).unwrap(), "12.34");
        assert_eq!(decimal(&[0, 0, 0, 4, 0xFF]).unwrap(), "-0.0001");
        assert_eq!(decimal(&[0xFF, 0xFF, 0xFF, 0xFD, 7]).unwrap(), "7E3");
        assert_eq!(decimal(&[0, 0, 0, 0, 7]).unwrap(), "7");
    }

    #[test]
    fn a_duration_reads_each_sign_and_unit() {
        assert_eq!(duration(&[2, 4, 6]).unwrap(), "1mo2d3ns");
        assert_eq!(duration(&[1, 0, 0]).unwrap(), "-1mo");
        assert_eq!(duration(&[0, 0, 0]).unwrap(), "0s");
        assert_eq!(duration(&[0, 0, 0x87, 0xD0]).unwrap(), "1us");
        assert!(duration(&[0, 0]).is_err());
    }

    #[test]
    fn a_timestamp_before_the_epoch_and_a_far_one_are_exact() {
        assert_eq!(
            timestamp(-1).unwrap().unwrap(),
            "1969-12-31 23:59:59.999+0000"
        );
        assert_eq!(timestamp(i64::MAX).unwrap(), None);
    }

    #[test]
    fn a_collection_is_json_that_the_server_reads_again() {
        let names = Kind::List(Box::new(Kind::Text));
        let raw = [0, 0, 0, 2, 0, 0, 0, 3, b'i', b'\'', b's', 0, 0, 0, 0];
        assert_eq!(text(&names, &raw), r#"["i's", ""]"#);
        let person = Kind::Udt(
            "person".into(),
            vec![("age".into(), Kind::Int), ("Full Name".into(), Kind::Text)],
        );
        assert_eq!(
            text(&person, &[0, 0, 0, 4, 0, 0, 0, 7]),
            r#"{"age": 7, "\"Full Name\"": null}"#
        );
        let embedding = class(
            "org.apache.cassandra.db.marshal.VectorType(org.apache.cassandra.db.marshal.FloatType , 2)",
        )
        .unwrap();
        assert_eq!(embedding.to_string(), "vector<float, 2>");
        assert_eq!(
            text(&embedding, &[0x3F, 0x80, 0, 0, 0x3D, 0xCC, 0xCC, 0xCD]),
            "[1, 0.1]"
        );
    }

    #[test]
    fn a_nested_type_from_a_bad_server_ends() {
        let raw: Vec<u8> = [0, 0x20].repeat(100);
        assert!(Kind::read(&mut Bytes(&raw), 0).is_err());
    }
}
