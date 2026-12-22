use crate::ffi::{Cell, Chunk, ColumnShape, ColumnType, Native, Vector};
use choscordb_driver_api::{
    Column, DriverError, ErrorKind, MICROS_PER_DAY, Result, Row, Value, geometry_text,
    push_civil_date, push_clock_time, single_as_double,
};
use std::fmt::Write;

const JSON: &str = "JSON";
const MAX_TIME_OFFSET: i128 = 57_599;

fn quoted_name(name: &str) -> String {
    let plain = name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if plain {
        name.to_owned()
    } else {
        crate::object::quote(name)
    }
}

fn fields(shapes: &[ColumnShape]) -> String {
    shapes
        .iter()
        .map(|shape| {
            let database_type = type_name(&shape.column_type);
            if shape.name.is_empty() {
                database_type
            } else {
                format!("{} {database_type}", quoted_name(&shape.name))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn type_name(column_type: &ColumnType) -> String {
    if let Some(alias) = &column_type.alias {
        return alias.clone();
    }
    match &column_type.native {
        Native::Boolean => "BOOLEAN",
        Native::TinyInt => "TINYINT",
        Native::SmallInt => "SMALLINT",
        Native::Integer => "INTEGER",
        Native::BigInt => "BIGINT",
        Native::UTinyInt => "UTINYINT",
        Native::USmallInt => "USMALLINT",
        Native::UInteger => "UINTEGER",
        Native::UBigInt => "UBIGINT",
        Native::HugeInt => "HUGEINT",
        Native::UHugeInt => "UHUGEINT",
        Native::Float => "FLOAT",
        Native::Double => "DOUBLE",
        Native::Decimal { width, scale } => return format!("DECIMAL({width},{scale})"),
        Native::Varchar => "VARCHAR",
        Native::Blob => "BLOB",
        Native::Bit => "BIT",
        Native::Date => "DATE",
        Native::Time => "TIME",
        Native::TimeNs => "TIME_NS",
        Native::TimeTz => "TIME WITH TIME ZONE",
        Native::Timestamp => "TIMESTAMP",
        Native::TimestampS => "TIMESTAMP_S",
        Native::TimestampMs => "TIMESTAMP_MS",
        Native::TimestampNs => "TIMESTAMP_NS",
        Native::TimestampTz => "TIMESTAMP WITH TIME ZONE",
        Native::Interval => "INTERVAL",
        Native::Uuid => "UUID",
        Native::Null => "NULL",
        Native::Enum(labels) => {
            let labels: Vec<String> = labels
                .iter()
                .map(|label| format!("'{}'", label.replace('\'', "''")))
                .collect();
            return format!("ENUM({})", labels.join(", "));
        }
        Native::List(element) => return format!("{}[]", type_name(element)),
        Native::Array(element, size) => return format!("{}[{size}]", type_name(element)),
        Native::Map(key, value) => {
            return format!("MAP({}, {})", type_name(key), type_name(value));
        }
        Native::Struct(shapes) => {
            let unnamed = shapes.iter().all(|shape| shape.name.is_empty());
            let name = if unnamed { "TUPLE" } else { "STRUCT" };
            return format!("{name}({})", fields(shapes));
        }
        Native::Union(shapes) => return format!("UNION({})", fields(shapes)),
        Native::Bignum => "BIGNUM",
        Native::Geometry => "GEOMETRY",
        Native::Other(41) => "VARIANT",
        Native::TimestampTzNs => "TIMESTAMP_NS WITH TIME ZONE",
        Native::Other(_) => "",
    }
    .into()
}

pub(crate) fn column(shape: &ColumnShape) -> Column {
    let (precision, scale) = match shape.column_type.native {
        Native::Decimal { width, scale } => (Some(width.into()), Some(scale.into())),
        _ => (None, None),
    };
    let database_type = type_name(&shape.column_type);
    Column {
        name: shape.name.clone(),
        timezone: database_type
            .ends_with("WITH TIME ZONE")
            .then(|| "with time zone".into()),
        database_type,
        precision,
        scale,
        nullable: None,
    }
}

pub(crate) fn schema_bytes(columns: &[Column]) -> usize {
    size_of::<Vec<Column>>()
        + columns
            .iter()
            .map(|column| size_of::<Column>() + column.name.len() + column.database_type.len())
            .sum::<usize>()
}

fn text(bytes: &[u8]) -> Option<String> {
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

pub(crate) fn cell_text(cell: Cell<'_>) -> Result<Option<String>> {
    Ok(Some(match cell {
        Cell::Null => return Ok(None),
        Cell::Boolean(value) => value.to_string(),
        Cell::Integer(value) => value.to_string(),
        Cell::Unsigned(value) => value.to_string(),
        Cell::Float(value) => value.to_string(),
        Cell::Double(value) => value.to_string(),
        Cell::Bytes(bytes) => text(bytes).ok_or_else(unreadable)?,
        _ => return Err(unreadable()),
    }))
}

fn unreadable() -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        "The DuckDB catalog returned an unreadable value",
    )
}

fn integer(value: i128) -> Value {
    i64::try_from(value).map_or_else(|_| Value::Decimal(value.to_string()), Value::Integer)
}

fn decimal(value: i128, scale: u8) -> String {
    let scale = usize::from(scale);
    if scale == 0 {
        return value.to_string();
    }
    let digits = format!("{:0width$}", value.unsigned_abs(), width = scale + 1);
    let (whole, fraction) = digits.split_at(digits.len() - scale);
    let sign = if value < 0 { "-" } else { "" };
    format!("{sign}{whole}.{fraction}")
}

fn infinite<T: PartialEq>(value: T, positive: T, negative: T) -> Option<String> {
    if value == positive {
        Some("infinity".into())
    } else if value == negative {
        Some("-infinity".into())
    } else {
        None
    }
}

fn dated(days: i64) -> String {
    let mut text = String::with_capacity(32);
    if push_civil_date(&mut text, days) {
        text.push_str(" (BC)");
    }
    text
}

fn date(days: i64) -> String {
    infinite(days, i32::MAX.into(), (-i32::MAX).into()).unwrap_or_else(|| dated(days))
}

fn time(value: i64, per_second: i64, digits: usize) -> String {
    let mut text = String::with_capacity(24);
    push_clock_time(
        &mut text,
        value.div_euclid(per_second),
        value.rem_euclid(per_second) as u32,
        digits,
    );
    text
}

fn time_with_offset(bits: i128) -> Option<String> {
    let mut text = time(i64::try_from(bits >> 24).ok()?, 1_000_000, 6);
    let offset = i64::try_from(MAX_TIME_OFFSET - (bits & 0xFF_FFFF)).ok()?;
    text.push(if offset < 0 { '-' } else { '+' });
    let offset = offset.abs();
    text.push_str(&format!("{:02}:{:02}", offset / 3600, offset / 60 % 60));
    if offset % 60 != 0 {
        text.push_str(&format!(":{:02}", offset % 60));
    }
    Some(text)
}

fn interval(months: i32, days: i32, micros: i64) -> String {
    let mut parts = Vec::new();
    for (count, unit) in [(months / 12, "year"), (months % 12, "month"), (days, "day")] {
        if count != 0 {
            let plural = if count.abs() == 1 { "" } else { "s" };
            parts.push(format!("{count} {unit}{plural}"));
        }
    }
    if micros != 0 || parts.is_empty() {
        let mut clock = String::new();
        if micros < 0 {
            clock.push('-');
        }
        let magnitude = micros.unsigned_abs();
        push_clock_time(
            &mut clock,
            (magnitude / 1_000_000) as i64,
            (magnitude % 1_000_000) as u32,
            6,
        );
        parts.push(clock);
    }
    parts.join(" ")
}

fn bits(bytes: &[u8]) -> Option<String> {
    let (padding, data) = bytes.split_first()?;
    let digits: String = data.iter().map(|byte| format!("{byte:08b}")).collect();
    digits.get(usize::from(*padding)..).map(str::to_owned)
}

fn blob_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for byte in bytes {
        if matches!(byte, b' '..=b'~') && !matches!(byte, b'\\' | b'\'' | b'"') {
            text.push(char::from(*byte));
        } else {
            text.push_str(&format!("\\x{byte:02X}"));
        }
    }
    text
}

fn timestamp(value: i64, per_second: i64, digits: usize) -> String {
    infinite(value, i64::MAX, -i64::MAX).unwrap_or_else(|| {
        let per_day = MICROS_PER_DAY / 1_000_000 * per_second;
        let clock = value.rem_euclid(per_day);
        let mut text = dated(value.div_euclid(per_day));
        text.push(' ');
        push_clock_time(
            &mut text,
            clock / per_second,
            (clock % per_second) as u32,
            digits,
        );
        text
    })
}

fn in_utc(text: String) -> String {
    if text.ends_with("infinity") {
        text
    } else {
        text + "+00:00"
    }
}

fn bignum(bytes: &[u8]) -> Option<String> {
    const HEADER_BYTES: usize = 3;
    const POSITIVE: u8 = 0x80;
    const LIMB: u64 = 1_000_000_000;
    let negative = bytes.first()? & POSITIVE == 0;
    let mut limbs: Vec<u64> = vec![0];
    for byte in bytes.get(HEADER_BYTES..)? {
        let mut carry = u64::from(if negative { !byte } else { *byte });
        for limb in &mut limbs {
            let value = (*limb << 8) + carry;
            *limb = value % LIMB;
            carry = value / LIMB;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    let (highest, rest) = limbs.split_last()?;
    let mut text = String::from(if negative { "-" } else { "" });
    text.push_str(&highest.to_string());
    for limb in rest.iter().rev() {
        text.push_str(&format!("{limb:09}"));
    }
    Some(text)
}

fn uuid(value: i128) -> String {
    let bits = value.cast_unsigned() ^ (1 << 127);
    let hex = format!("{bits:032x}");
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

fn scalar_text(column_type: &ColumnType, cell: &Cell<'_>) -> Option<String> {
    let long = |value: &i128| i64::try_from(*value).ok();
    Some(match (&column_type.native, cell) {
        (_, Cell::Boolean(value)) => value.to_string(),
        (Native::Decimal { scale, .. }, Cell::Integer(value)) => decimal(*value, *scale),
        (Native::Date, Cell::Integer(value)) => date(long(value)?),
        (Native::Time, Cell::Integer(value)) => time(long(value)?, 1_000_000, 6),
        (Native::TimeNs, Cell::Integer(value)) => time(long(value)?, 1_000_000_000, 9),
        (Native::TimeTz, Cell::Integer(value)) => time_with_offset(*value)?,
        (Native::Timestamp, Cell::Integer(value)) => timestamp(long(value)?, 1_000_000, 6),
        (Native::TimestampS, Cell::Integer(value)) => timestamp(long(value)?, 1, 0),
        (Native::TimestampMs, Cell::Integer(value)) => timestamp(long(value)?, 1_000, 3),
        (Native::TimestampNs, Cell::Integer(value)) => timestamp(long(value)?, 1_000_000_000, 9),
        (Native::TimestampTz, Cell::Integer(value)) => {
            in_utc(timestamp(long(value)?, 1_000_000, 6))
        }
        (Native::TimestampTzNs, Cell::Integer(value)) => {
            in_utc(timestamp(long(value)?, 1_000_000_000, 9))
        }
        (Native::Uuid, Cell::Integer(value)) => uuid(*value),
        (_, Cell::Integer(value)) => value.to_string(),
        (_, Cell::Unsigned(value)) => value.to_string(),
        (_, Cell::Float(value)) => format!("{value:?}"),
        (_, Cell::Double(value)) => format!("{value:?}"),
        (Native::Bit, Cell::Bytes(bytes)) => bits(bytes)?,
        (Native::Bignum, Cell::Bytes(bytes)) => bignum(bytes)?,
        (Native::Geometry, Cell::Bytes(bytes)) => geometry_text(bytes, true, false).ok()?,
        (Native::Blob, Cell::Bytes(bytes)) => blob_text(bytes),
        (_, Cell::Bytes(bytes)) => text(bytes)?,
        (
            _,
            Cell::Interval {
                months,
                days,
                micros,
            },
        ) => interval(*months, *days, *micros),
        _ => return None,
    })
}

fn push_nested_text(out: &mut String, text: &str) {
    let special = |c: char| "\\\"'(),:=[]{}".contains(c);
    let quoted = text.is_empty()
        || text.contains(special)
        || text.starts_with(char::is_whitespace)
        || text.ends_with(char::is_whitespace)
        || text.eq_ignore_ascii_case("null");
    if !quoted {
        out.push_str(text);
        return;
    }
    out.push('\'');
    for c in text.chars() {
        if matches!(c, '\\' | '\'') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('\'');
}

fn push_list(
    out: &mut String,
    [open, close]: [char; 2],
    count: impl Iterator<Item = usize>,
    mut item: impl FnMut(&mut String, usize) -> Option<()>,
) -> Option<()> {
    out.push(open);
    for (position, index) in count.enumerate() {
        if position > 0 {
            out.push_str(", ");
        }
        item(out, index)?;
    }
    out.push(close);
    Some(())
}

fn push_nested(
    out: &mut String,
    vector: &Vector,
    column_type: &ColumnType,
    row: usize,
) -> Option<()> {
    match (&column_type.native, vector.cell(&column_type.native, row)) {
        (_, Cell::Null) => out.push_str("NULL"),
        (Native::List(element) | Native::Array(element, _), Cell::Items { elements, range }) => {
            push_list(out, ['[', ']'], range, |out, index| {
                push_nested(out, elements, element, index)
            })?
        }
        (
            Native::Map(key, value),
            Cell::Entries {
                keys,
                values,
                range,
            },
        ) => push_list(out, ['{', '}'], range, |out, index| {
            push_nested(out, keys, key, index)?;
            out.push('=');
            push_nested(out, values, value, index)
        })?,
        (Native::Struct(shapes), Cell::Fields(children)) => {
            let unnamed = shapes.iter().all(|shape| shape.name.is_empty());
            let brackets = if unnamed { ['(', ')'] } else { ['{', '}'] };
            push_list(out, brackets, 0..shapes.len(), |out, index| {
                let shape = shapes.get(index)?;
                if !unnamed {
                    write!(out, "'{}': ", shape.name.replace('\'', "\\'")).ok()?;
                }
                push_nested(out, children.get(index)?, &shape.column_type, row)
            })?;
        }
        (Native::Union(shapes), Cell::Member { index, value }) => {
            push_nested(out, value, &shapes.get(index)?.column_type, row)?;
        }
        (_, cell) => {
            let text = scalar_text(column_type, &cell)?;
            if column_type.alias.as_deref() == Some(JSON) {
                out.push_str(&text);
            } else {
                push_nested_text(out, &text);
            }
        }
    }
    Some(())
}

fn decoded(vector: &Vector, column_type: &ColumnType, row: usize) -> Option<Value> {
    let native = &column_type.native;
    let cell = vector.cell(native, row);
    Some(match (native, &cell) {
        (_, Cell::Null) => Value::Null,
        (_, Cell::Boolean(value)) => Value::Bool(*value),
        (_, Cell::Float(value)) => Value::Real(single_as_double(*value)),
        (_, Cell::Double(value)) => Value::Real(*value),
        (Native::Blob, Cell::Bytes(bytes)) => Value::Binary(bytes.to_vec()),
        (_, Cell::Unsigned(value)) => {
            i64::try_from(*value).map_or_else(|_| Value::Decimal(value.to_string()), Value::Integer)
        }
        (
            Native::TinyInt
            | Native::SmallInt
            | Native::Integer
            | Native::BigInt
            | Native::UTinyInt
            | Native::USmallInt
            | Native::UInteger
            | Native::UBigInt
            | Native::HugeInt,
            Cell::Integer(value),
        ) => integer(*value),
        (Native::Decimal { .. } | Native::Bignum, _) => {
            Value::Decimal(scalar_text(column_type, &cell)?)
        }
        (Native::Date, _) => Value::Date(scalar_text(column_type, &cell)?),
        (Native::Time | Native::TimeNs | Native::TimeTz, _) => {
            Value::Time(scalar_text(column_type, &cell)?)
        }
        (
            Native::Timestamp
            | Native::TimestampS
            | Native::TimestampMs
            | Native::TimestampNs
            | Native::TimestampTz
            | Native::TimestampTzNs,
            _,
        ) => Value::Timestamp(scalar_text(column_type, &cell)?),
        (Native::Uuid, _) => Value::Uuid(scalar_text(column_type, &cell)?),
        (Native::Varchar, _) if column_type.alias.as_deref() == Some(JSON) => {
            Value::Json(scalar_text(column_type, &cell)?)
        }
        (Native::List(_) | Native::Array(..) | Native::Map(..) | Native::Struct(_), _) => {
            let mut text = String::new();
            push_nested(&mut text, vector, column_type, row)?;
            Value::Text(text)
        }
        (Native::Union(_), _) => {
            let mut text = String::new();
            push_nested(&mut text, vector, column_type, row)?;
            Value::FallbackText {
                text,
                database_type: type_name(column_type),
            }
        }
        _ => Value::Text(scalar_text(column_type, &cell)?),
    })
}

pub(crate) fn row(chunk: &Chunk, index: usize) -> Row {
    chunk
        .columns()
        .map(|(vector, column_type)| {
            decoded(vector, column_type, index).unwrap_or_else(|| Value::Unavailable {
                database_type: type_name(column_type),
                reason: "ChoscorDB cannot show this DuckDB type. Cast it to VARCHAR.".into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_and_decimals_keep_every_digit() {
        assert_eq!(integer(-7), Value::Integer(-7));
        assert_eq!(
            integer(i128::MAX),
            Value::Decimal("170141183460469231731687303715884105727".into())
        );
        for (value, scale, expected) in [
            (5, 2, "0.05"),
            (-1234, 2, "-12.34"),
            (-5, 3, "-0.005"),
            (77, 0, "77"),
            (i128::MIN, 1, "-17014118346046923173168730371588410572.8"),
        ] {
            assert_eq!(decimal(value, scale), expected);
        }
    }

    #[test]
    fn times_and_dates_match_the_engine_text() {
        assert_eq!(timestamp(-1, 1_000_000, 6), "1969-12-31 23:59:59.999999");
        assert_eq!(timestamp(1_500, 1_000, 3), "1970-01-01 00:00:01.5");
        assert_eq!(timestamp(i64::MAX, 1, 0), "infinity");
        assert_eq!(timestamp(-i64::MAX, 1, 0), "-infinity");
        assert_eq!(date(-719_163), "0001-12-31 (BC)");
        assert_eq!(date(i32::MAX.into()), "infinity");
        assert_eq!(time(86_400_000_000, 1_000_000, 6), "24:00:00");
    }

    #[test]
    fn intervals_match_the_engine_text() {
        for ((months, days, micros), expected) in [
            (
                (14, -3, 14_706_500_000),
                "1 year 2 months -3 days 04:05:06.5",
            ),
            ((-1, 0, 0), "-1 month"),
            ((0, 0, 0), "00:00:00"),
            ((0, 0, -1_250_000), "-00:00:01.25"),
            ((0, 1, 360_000_000_000), "1 day 100:00:00"),
        ] {
            assert_eq!(interval(months, days, micros), expected);
        }
    }

    #[test]
    fn nested_text_is_quoted_when_it_could_be_misread() {
        for (text, expected) in [
            ("x y", "x y"),
            ("it's", "'it\\'s'"),
            ("b\\s", "'b\\\\s'"),
            ("a,b", "'a,b'"),
            (" z", "' z'"),
            ("", "''"),
            ("null", "'null'"),
        ] {
            let mut out = String::new();
            push_nested_text(&mut out, text);
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn a_bignum_keeps_every_digit_and_its_sign() {
        let positive = [&[0x80, 0, 9][..], &[1, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
        let negative: Vec<u8> = positive.iter().map(|byte| !byte).collect();
        assert_eq!(bignum(&positive).unwrap(), "18446744073709551616");
        assert_eq!(bignum(&negative).unwrap(), "-18446744073709551616");
        assert_eq!(bignum(&[0x80, 0, 1, 0]).unwrap(), "0");
        assert_eq!(bignum(&[]), None);
    }

    #[test]
    fn a_uuid_restores_its_sign_bit() {
        assert_eq!(uuid(i128::MIN), "00000000-0000-0000-0000-000000000000");
        assert_eq!(uuid(-1), "7fffffff-ffff-ffff-ffff-ffffffffffff");
    }
}
