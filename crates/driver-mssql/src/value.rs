use choscordb_driver_api::{Column, Result, Value, real_text, single_as_double};
use mssql_tds::{
    datatypes::{
        column_values::{ColumnValues, SqlDateTime, SqlDateTime2, SqlDateTimeOffset, SqlTime},
        sql_string::{EncodingType, SqlString},
        sqldatatypes::TdsDataType,
    },
    query::metadata::ColumnMetadata,
};

const ROWVERSION_USER_TYPE: u32 = 80;
const HUNDREDS_OF_NANOSECONDS: u64 = 10_000_000;
const DAYS_FROM_0001_TO_1900: i64 = 693_595;
const DAYS_FROM_0000_03_01_TO_0001: i64 = 306;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Plain,
    RowVersion,
    Json,
    Variant,
}

pub(crate) fn sized(name: &str, length: Option<usize>) -> String {
    match length {
        Some(length) => format!("{name}({length})"),
        None => format!("{name}(max)"),
    }
}

fn udt_name(meta: &ColumnMetadata) -> String {
    meta.type_info
        .udt_info()
        .map_or_else(|| "udt".into(), |info| info.type_name().to_owned())
}

fn type_name(meta: &ColumnMetadata) -> String {
    use TdsDataType as T;
    let length = (!meta.is_plp()).then_some(meta.type_info.length);
    let scale = meta.get_scale();
    let scaled = |name: &str| match scale {
        Some(scale) => format!("{name}({scale})"),
        None => name.to_owned(),
    };
    let by_length = |choices: &[(usize, &str)], fallback: &str| {
        choices
            .iter()
            .find(|(bytes, _)| Some(*bytes) == length)
            .map_or(fallback, |(_, name)| *name)
            .to_owned()
    };
    match meta.data_type {
        T::Int1 => "tinyint".into(),
        T::Int2 => "smallint".into(),
        T::Int4 => "int".into(),
        T::Int8 => "bigint".into(),
        T::IntN => by_length(&[(1, "tinyint"), (2, "smallint"), (8, "bigint")], "int"),
        T::Bit | T::BitN => "bit".into(),
        T::Flt4 => "real".into(),
        T::Flt8 => "float".into(),
        T::FltN => by_length(&[(4, "real")], "float"),
        T::Money => "money".into(),
        T::Money4 => "smallmoney".into(),
        T::MoneyN => by_length(&[(4, "smallmoney")], "money"),
        T::DateTime => "datetime".into(),
        T::DateTim4 => "smalldatetime".into(),
        T::DateTimeN => by_length(&[(4, "smalldatetime")], "datetime"),
        T::DateN => "date".into(),
        T::TimeN => scaled("time"),
        T::DateTime2N => scaled("datetime2"),
        T::DateTimeOffsetN => scaled("datetimeoffset"),
        T::Decimal | T::DecimalN | T::Numeric | T::NumericN => {
            let name = if matches!(meta.data_type, T::Decimal | T::DecimalN) {
                "decimal"
            } else {
                "numeric"
            };
            match (meta.get_precision(), scale) {
                (Some(precision), Some(scale)) => format!("{name}({precision},{scale})"),
                _ => name.into(),
            }
        }
        T::Guid => "uniqueidentifier".into(),
        T::Char | T::BigChar => sized("char", length),
        T::VarChar | T::BigVarChar => sized("varchar", length),
        T::NChar => sized("nchar", length.map(|bytes| bytes / 2)),
        T::NVarChar => sized("nvarchar", length.map(|bytes| bytes / 2)),
        T::Binary | T::BigBinary if meta.user_type == ROWVERSION_USER_TYPE => "rowversion".into(),
        T::Binary | T::BigBinary => sized("binary", length),
        T::VarBinary | T::BigVarBinary => sized("varbinary", length),
        T::Text => "text".into(),
        T::NText => "ntext".into(),
        T::Image => "image".into(),
        T::Xml => "xml".into(),
        T::Json => "json".into(),
        T::Vector => "vector".into(),
        T::SsVariant => "sql_variant".into(),
        T::Udt => udt_name(meta),
        T::SqlTable => "table".into(),
        T::Void | T::None => String::new(),
    }
}

pub(crate) fn kind(meta: &ColumnMetadata) -> Kind {
    match meta.data_type {
        TdsDataType::Json => Kind::Json,
        TdsDataType::SsVariant => Kind::Variant,
        TdsDataType::BigBinary | TdsDataType::Binary | TdsDataType::BigVarBinary
            if meta.user_type == ROWVERSION_USER_TYPE =>
        {
            Kind::RowVersion
        }
        _ => Kind::Plain,
    }
}

pub(crate) fn columns(metadata: &[ColumnMetadata], max_bytes: usize) -> Result<Vec<Column>> {
    let mut bytes = std::mem::size_of::<Vec<Column>>();
    let mut columns = Vec::with_capacity(metadata.len());
    for meta in metadata {
        let database_type = type_name(meta);
        let exact = database_type.starts_with("decimal") || database_type.starts_with("numeric");
        bytes += std::mem::size_of::<Column>() + meta.column_name.len() + database_type.len();
        if bytes > max_bytes {
            return Err(crate::error::schema_limit());
        }
        columns.push(Column {
            name: meta.column_name.clone(),
            precision: meta.get_precision().filter(|_| exact).map(u32::from),
            scale: meta.get_scale().filter(|_| exact).map(i32::from),
            timezone: database_type
                .starts_with("datetimeoffset")
                .then(|| "with time zone".into()),
            database_type,
            nullable: Some(meta.is_nullable()),
        });
    }
    if bytes > max_bytes {
        return Err(crate::error::schema_limit());
    }
    Ok(columns)
}

pub(crate) fn date_text(days_from_0001: i64) -> String {
    let days = days_from_0001 + DAYS_FROM_0000_03_01_TO_0001;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = era * 400 + year_of_era + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn time_text(ticks: u64, scale: u8) -> String {
    let seconds = ticks / HUNDREDS_OF_NANOSECONDS;
    let clock = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    let digits = usize::from(scale.min(7));
    if digits == 0 {
        return clock;
    }
    let fraction = format!("{:07}", ticks % HUNDREDS_OF_NANOSECONDS);
    format!("{clock}.{}", &fraction[..digits])
}

fn time(value: &SqlTime) -> String {
    time_text(value.time_nanoseconds, value.scale)
}

fn datetime2(value: &SqlDateTime2) -> String {
    format!("{} {}", date_text(i64::from(value.days)), time(&value.time))
}

fn datetime(value: &SqlDateTime) -> String {
    let milliseconds = (u64::from(value.time) * 10 + 1) / 3;
    let days = i64::from(value.days) + DAYS_FROM_0001_TO_1900;
    format!(
        "{} {}",
        date_text(days),
        time_text(milliseconds * 10_000, 3)
    )
}

fn datetimeoffset(value: &SqlDateTimeOffset) -> String {
    const DAY: i64 = 86_400 * HUNDREDS_OF_NANOSECONDS as i64;
    let offset = i64::from(value.offset);
    let utc = i64::try_from(value.datetime2.time.time_nanoseconds).unwrap_or(0);
    let local = utc + offset * 60 * HUNDREDS_OF_NANOSECONDS as i64;
    let days = i64::from(value.datetime2.days) + local.div_euclid(DAY);
    format!(
        "{} {} {}{:02}:{:02}",
        date_text(days),
        time_text(
            local.rem_euclid(DAY).unsigned_abs(),
            value.datetime2.time.scale
        ),
        if offset < 0 { '-' } else { '+' },
        offset.abs() / 60,
        offset.abs() % 60
    )
}

pub(crate) fn money_text(units: i64) -> String {
    let magnitude = units.unsigned_abs();
    format!(
        "{}{}.{:04}",
        if units < 0 { "-" } else { "" },
        magnitude / 10_000,
        magnitude % 10_000
    )
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(2 + bytes.len() * 2);
    text.push_str("0x");
    for byte in bytes {
        write!(text, "{byte:02X}").expect("writing to a string cannot fail");
    }
    text
}

fn utf16_text(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
    SqlString::decode(body, EncodingType::Utf16)
}

pub(crate) fn cell(kind: Kind, value: ColumnValues) -> Value {
    use ColumnValues as C;
    if kind == Kind::Variant {
        return match text(value) {
            Some(text) => Value::FallbackText {
                text,
                database_type: "sql_variant".into(),
            },
            None => Value::Null,
        };
    }
    match value {
        C::Null => Value::Null,
        C::TinyInt(value) => Value::Integer(value.into()),
        C::SmallInt(value) => Value::Integer(value.into()),
        C::Int(value) => Value::Integer(value.into()),
        C::BigInt(value) => Value::Integer(value),
        C::Real(value) => Value::Real(single_as_double(value)),
        C::Float(value) => Value::Real(value),
        C::Decimal(value) | C::Numeric(value) => Value::Decimal(value.to_string()),
        C::Bit(value) => Value::Bool(value),
        C::String(value) => Value::Text(value.to_utf8_string()),
        C::DateTime(value) => Value::Timestamp(datetime(&value)),
        C::Date(value) => Value::Date(date_text(value.get_days().into())),
        C::Time(value) => Value::Time(time(&value)),
        C::DateTime2(value) => Value::Timestamp(datetime2(&value)),
        C::DateTimeOffset(value) => Value::Timestamp(datetimeoffset(&value)),
        C::SmallDateTime(value) => Value::Timestamp(format!(
            "{} {:02}:{:02}:00",
            date_text(i64::from(value.days) + DAYS_FROM_0001_TO_1900),
            value.time / 60,
            value.time % 60
        )),
        C::SmallMoney(value) => Value::Decimal(money_text(value.int_val.into())),
        C::Money(value) => Value::Decimal(money_text(
            i64::from(value.msb_part) << 32 | i64::from(value.lsb_part.cast_unsigned()),
        )),
        C::Bytes(value) if kind == Kind::RowVersion => Value::Text(hex(&value)),
        C::Bytes(value) => Value::Binary(value),
        C::Xml(value) => Value::Text(utf16_text(&value.bytes)),
        C::Uuid(value) => Value::Uuid(value.to_string()),
        C::Json(value) => Value::Json(String::from_utf8_lossy(&value.bytes).into_owned()),
        C::Vector(value) => match value.as_f32() {
            Some(numbers) => Value::Json(format!(
                "[{}]",
                numbers
                    .iter()
                    .map(f32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            )),
            None => Value::Unavailable {
                database_type: "vector".into(),
                reason: "ChoscorDB does not read this vector element type".into(),
            },
        },
    }
}

pub(crate) fn wire_bytes(row: &[ColumnValues]) -> usize {
    row.iter()
        .map(|value| {
            std::mem::size_of::<ColumnValues>()
                + match value {
                    ColumnValues::String(value) => value.bytes.len(),
                    ColumnValues::Bytes(value) => value.len(),
                    ColumnValues::Xml(value) => value.bytes.len(),
                    ColumnValues::Json(value) => value.bytes.len(),
                    _ => 0,
                }
        })
        .sum()
}

pub(crate) fn text(value: ColumnValues) -> Option<String> {
    match cell(Kind::Plain, value) {
        Value::Null => None,
        Value::Bool(value) => Some(u8::from(value).to_string()),
        Value::Integer(value) => Some(value.to_string()),
        Value::Real(value) => Some(real_text(value)),
        Value::Decimal(text)
        | Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text) => Some(text),
        Value::Binary(bytes) => Some(hex(&bytes)),
        Value::FallbackText { .. }
        | Value::DeferredFallback { .. }
        | Value::Unavailable { .. }
        | Value::Deferred { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_counts_become_calendar_dates() {
        for (days, text) in [
            (0, "0001-01-01"),
            (58, "0001-02-28"),
            (59, "0001-03-01"),
            (DAYS_FROM_0001_TO_1900, "1900-01-01"),
            (DAYS_FROM_0001_TO_1900 - 53_690, "1753-01-01"),
            (738_885, "2024-01-01"),
            (738_944, "2024-02-29"),
            (3_652_058, "9999-12-31"),
        ] {
            assert_eq!(date_text(days), text);
        }
    }

    #[test]
    fn times_keep_the_declared_scale() {
        assert_eq!(time_text(110_451_234_567, 7), "03:04:05.1234567");
        assert_eq!(time_text(110_451_234_567, 2), "03:04:05.12");
        assert_eq!(time_text(110_451_234_567, 0), "03:04:05");
    }

    #[test]
    fn datetime_ticks_round_as_the_server_shows_them() {
        let text = |time| datetime(&SqlDateTime { days: 0, time });
        assert_eq!(text(0), "1900-01-01 00:00:00.000");
        assert_eq!(text(1), "1900-01-01 00:00:00.003");
        assert_eq!(text(2), "1900-01-01 00:00:00.007");
        assert_eq!(text(299), "1900-01-01 00:00:00.997");
    }

    #[test]
    fn offsets_show_the_local_time() {
        let value = |time_nanoseconds, offset| SqlDateTimeOffset {
            datetime2: SqlDateTime2 {
                days: 738_885,
                time: SqlTime {
                    time_nanoseconds,
                    scale: 0,
                },
            },
            offset,
        };
        let hour = 3600 * HUNDREDS_OF_NANOSECONDS;
        assert_eq!(
            datetimeoffset(&value(23 * hour, 330)),
            "2024-01-02 04:30:00 +05:30"
        );
        assert_eq!(
            datetimeoffset(&value(hour, -90)),
            "2023-12-31 23:30:00 -01:30"
        );
    }

    #[test]
    fn money_is_exact() {
        assert_eq!(money_text(-12_345), "-1.2345");
        assert_eq!(money_text(i64::MIN), "-922337203685477.5808");
        assert_eq!(money_text(5), "0.0005");
    }
}
