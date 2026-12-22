use crate::error::{schema_limit, unreadable};
use bytes::Bytes;
use choscordb_driver_api::{
    Column, Result, Row, Value, clickhouse_interval, clickhouse_value_type,
};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Integer,
    Real,
    Decimal,
    Bool,
    Date,
    Time,
    Timestamp,
    Uuid,
    Json,
    Binary,
    Text,
}

fn stored_type(database_type: &str) -> &str {
    let value = clickhouse_value_type(database_type);
    value
        .strip_prefix("SimpleAggregateFunction(")
        .and_then(|inner| inner.strip_suffix(')')?.split_once(", "))
        .map_or(value, |(_, stored)| clickhouse_value_type(stored))
}

pub(crate) fn kind(database_type: &str) -> Kind {
    let stored = stored_type(database_type);
    let head = stored.split('(').next().unwrap_or_default();
    match head {
        "Int8" | "Int16" | "Int32" | "Int64" | "Int128" | "Int256" | "Int512" | "UInt8"
        | "UInt16" | "UInt32" | "UInt64" | "UInt128" | "UInt256" | "UInt512" => Kind::Integer,
        "Float32" | "Float64" | "BFloat16" => Kind::Real,
        "Decimal" => Kind::Decimal,
        "Bool" => Kind::Bool,
        "Date" | "Date32" => Kind::Date,
        "Time" | "Time64" => Kind::Time,
        "DateTime" | "DateTime64" => Kind::Timestamp,
        "UUID" => Kind::Uuid,
        "JSON" => Kind::Json,
        "AggregateFunction" => Kind::Binary,
        _ if clickhouse_interval(stored) => Kind::Integer,
        _ => Kind::Text,
    }
}

pub(crate) fn nullable(database_type: &str) -> bool {
    let value = database_type
        .strip_prefix("LowCardinality(")
        .unwrap_or(database_type);
    value.starts_with("Nullable(")
}

fn arguments(stored: &str) -> impl Iterator<Item = &str> {
    stored
        .split_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|argument| !argument.is_empty())
}

pub(crate) fn column(name: String, database_type: String) -> Column {
    let stored = stored_type(&database_type);
    let mut precision = None;
    let mut scale = None;
    let mut timezone = None;
    match kind(&database_type) {
        Kind::Decimal => {
            let mut numbers = arguments(stored);
            precision = numbers.next().and_then(|text| text.parse().ok());
            scale = numbers.next().and_then(|text| text.parse().ok());
        }
        Kind::Timestamp => {
            timezone = arguments(stored)
                .find_map(|text| text.strip_prefix('\'')?.strip_suffix('\''))
                .map(str::to_owned);
        }
        _ => {}
    }
    Column {
        name,
        precision,
        scale,
        timezone,
        nullable: Some(nullable(&database_type)),
        database_type,
    }
}

pub(crate) fn columns(names: &[u8], types: &[u8], max_bytes: usize) -> Result<Vec<Column>> {
    let text = |line: &[u8]| -> Vec<String> {
        fields(line)
            .map(|field| {
                field.map_or_else(
                    || "\\N".to_owned(),
                    |bytes| String::from_utf8_lossy(&bytes).into_owned(),
                )
            })
            .collect()
    };
    let (names, types) = (text(names), text(types));
    if names.len() != types.len() {
        return Err(unreadable("a result header"));
    }
    let bytes = std::mem::size_of::<Vec<Column>>()
        + names
            .iter()
            .zip(&types)
            .map(|(name, kind)| std::mem::size_of::<Column>() + name.len() + kind.len())
            .sum::<usize>();
    if bytes > max_bytes {
        return Err(schema_limit());
    }
    Ok(names
        .into_iter()
        .zip(types)
        .map(|(name, kind)| column(name, kind))
        .collect())
}

fn has_quoted_parts(field: &[u8]) -> bool {
    let mut bytes = field.iter();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => {
                bytes.next();
            }
            b'\'' => return true,
            _ => {}
        }
    }
    false
}

fn unescaped(field: &[u8]) -> Cow<'_, [u8]> {
    if !field.contains(&b'\\') || has_quoted_parts(field) {
        return Cow::Borrowed(field);
    }
    let mut output = Vec::with_capacity(field.len());
    let mut bytes = field.iter().copied();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            output.push(byte);
            continue;
        }
        output.push(match bytes.next() {
            Some(b'b') => 0x08,
            Some(b'f') => 0x0c,
            Some(b'n') => b'\n',
            Some(b'r') => b'\r',
            Some(b't') => b'\t',
            Some(b'0') => 0,
            Some(other) => other,
            None => b'\\',
        });
    }
    Cow::Owned(output)
}

pub(crate) fn fields(line: &[u8]) -> impl Iterator<Item = Option<Cow<'_, [u8]>>> {
    line.split(|byte| *byte == b'\t')
        .map(|field| (field != b"\\N").then(|| unescaped(field)))
}

fn cell(kind: Kind, bytes: Cow<'_, [u8]>) -> Value {
    if kind == Kind::Binary {
        return Value::Binary(bytes.into_owned());
    }
    let text = match String::from_utf8(bytes.into_owned()) {
        Ok(text) => text,
        Err(error) => return Value::Binary(error.into_bytes()),
    };
    match kind {
        Kind::Integer => text
            .parse()
            .map_or_else(|_| Value::Decimal(text), Value::Integer),
        Kind::Real => match text.parse() {
            Ok(value) => Value::Real(value),
            Err(_) => Value::Text(text),
        },
        Kind::Bool => match text.as_str() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::Text(text),
        },
        Kind::Decimal => Value::Decimal(text),
        Kind::Date => Value::Date(text),
        Kind::Time => Value::Time(text),
        Kind::Timestamp => Value::Timestamp(text),
        Kind::Uuid => Value::Uuid(text),
        Kind::Json => Value::Json(text),
        Kind::Text | Kind::Binary => Value::Text(text),
    }
}

#[derive(Clone, Debug)]
pub(crate) enum RowShape {
    Cells(std::sync::Arc<[Kind]>),
    Line,
}

impl RowShape {
    pub(crate) fn of(columns: &[Column]) -> Self {
        Self::Cells(
            columns
                .iter()
                .map(|column| kind(&column.database_type))
                .collect(),
        )
    }

    pub(crate) fn row(&self, line: &Bytes) -> Result<Row> {
        let Self::Cells(kinds) = self else {
            return Ok(vec![cell(Kind::Text, Cow::Borrowed(line))]);
        };
        let row: Row = fields(line)
            .zip(kinds.iter())
            .map(|(field, kind)| field.map_or(Value::Null, |bytes| cell(*kind, bytes)))
            .collect();
        if line.iter().filter(|byte| **byte == b'\t').count() + 1 != kinds.len() {
            return Err(crate::error::exception(&String::from_utf8_lossy(line))
                .unwrap_or_else(|| unreadable("a row")));
        }
        Ok(row)
    }
}

pub(crate) fn enum_choices(database_type: &str) -> Vec<String> {
    let stored = stored_type(database_type);
    if !stored.starts_with("Enum") {
        return Vec::new();
    }
    let mut choices = Vec::new();
    let mut characters = stored.chars();
    while characters.by_ref().any(|character| character == '\'') {
        let mut choice = String::new();
        while let Some(character) = characters.next() {
            match character {
                '\'' => break,
                '\\' => choice.extend(characters.next()),
                other => choice.push(other),
            }
        }
        choices.push(choice);
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_select_the_value_kind_through_their_wrappers() {
        for (name, expected) in [
            ("UInt64", Kind::Integer),
            ("LowCardinality(Nullable(String))", Kind::Text),
            ("Nullable(DateTime64(3, 'UTC'))", Kind::Timestamp),
            ("SimpleAggregateFunction(sum, UInt64)", Kind::Integer),
            ("Array(UInt8)", Kind::Text),
            ("Decimal(18, 2)", Kind::Decimal),
            ("JSON(max_dynamic_paths=8)", Kind::Json),
        ] {
            assert_eq!(kind(name), expected, "{name}");
        }
    }

    #[test]
    fn columns_describe_precision_zone_and_nullability() {
        let decimal = column("a".into(), "Nullable(Decimal(18, 2))".into());
        assert_eq!(
            (decimal.precision, decimal.scale, decimal.nullable),
            (Some(18), Some(2), Some(true))
        );
        let time = column("t".into(), "DateTime64(3, 'Asia/Ho_Chi_Minh')".into());
        assert_eq!(time.timezone.as_deref(), Some("Asia/Ho_Chi_Minh"));
        assert_eq!(time.nullable, Some(false));
    }

    #[test]
    fn rows_decode_escapes_nulls_and_wide_numbers() {
        let shape = RowShape::Cells(
            [
                Kind::Text,
                Kind::Text,
                Kind::Integer,
                Kind::Integer,
                Kind::Bool,
                Kind::Text,
            ]
            .into(),
        );
        let row = shape
            .row(&Bytes::from_static(
                b"a\\tb\\\\n\\'\t\\N\t-7\t18446744073709551615\ttrue\t\xff\x00",
            ))
            .unwrap();
        assert!(
            row == vec![
                Value::Text("a\tb\\n'".into()),
                Value::Null,
                Value::Integer(-7),
                Value::Decimal("18446744073709551615".into()),
                Value::Bool(true),
                Value::Binary(vec![0xff, 0]),
            ]
        );
        assert!(shape.row(&Bytes::from_static(b"one")).is_err());
    }

    #[test]
    fn a_composite_value_keeps_the_escapes_of_its_strings() {
        let shape = RowShape::Cells([Kind::Text].into());
        for (line, shown) in [
            (r"['a',NULL,'it\'s \\ x']", r"['a',NULL,'it\'s \\ x']"),
            (r"it\'s [\\]", r"it's [\]"),
        ] {
            assert!(
                shape.row(&Bytes::from_static(line.as_bytes())).unwrap()
                    == [Value::Text(shown.into())],
                "{line}"
            );
        }
    }

    #[test]
    fn an_old_server_error_in_a_row_becomes_the_error() {
        let shape = RowShape::Cells([Kind::Integer, Kind::Integer].into());
        let error = shape
            .row(&Bytes::from_static(b"Code: 395. DB::Exception: stopped"))
            .unwrap_err();
        assert_eq!(error.message, "stopped");
    }

    #[test]
    fn enum_types_list_their_names() {
        assert_eq!(
            enum_choices("Nullable(Enum8('a' = 1, 'it\\'s' = 2))"),
            ["a", "it's"]
        );
        assert!(enum_choices("String").is_empty());
    }
}
