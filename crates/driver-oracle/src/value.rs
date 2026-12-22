use choscordb_driver_api::{Column, Value, single_as_double};
use oracle::sql_type::OracleType;

pub(crate) const BFILE_UNAVAILABLE: &str = "ChoscorDB does not read Oracle BFILE values";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Integer,
    Number,
    Decimal,
    SingleReal,
    Real,
    Bool,
    Text,
    Timestamp,
    Binary,
    Json,
    Unavailable(&'static str),
}

pub(crate) fn kind(oracle_type: &OracleType) -> Kind {
    match oracle_type {
        OracleType::Int64 => Kind::Integer,
        OracleType::Number(precision, 0) if (1..=18).contains(precision) => Kind::Integer,
        OracleType::Number(_, scale) if *scale > 0 => Kind::Decimal,
        OracleType::Number(_, _) => Kind::Number,
        OracleType::Float(_) => Kind::Decimal,
        OracleType::BinaryFloat => Kind::SingleReal,
        OracleType::BinaryDouble => Kind::Real,
        OracleType::Boolean => Kind::Bool,
        OracleType::Varchar2(_)
        | OracleType::NVarchar2(_)
        | OracleType::Char(_)
        | OracleType::NChar(_)
        | OracleType::Rowid
        | OracleType::Long
        | OracleType::CLOB
        | OracleType::NCLOB
        | OracleType::Xml
        | OracleType::IntervalDS(_, _)
        | OracleType::IntervalYM(_) => Kind::Text,
        OracleType::Date
        | OracleType::Timestamp(_)
        | OracleType::TimestampTZ(_)
        | OracleType::TimestampLTZ(_) => Kind::Timestamp,
        OracleType::Raw(_) | OracleType::LongRaw | OracleType::BLOB => Kind::Binary,
        OracleType::Json => Kind::Json,
        OracleType::BFILE => Kind::Unavailable(BFILE_UNAVAILABLE),
        OracleType::RefCursor => {
            Kind::Unavailable("ChoscorDB does not read Oracle cursor values in a result cell")
        }
        OracleType::Object(_) => {
            Kind::Unavailable("ChoscorDB does not read Oracle object and collection values")
        }
        _ => Kind::Unavailable("ChoscorDB does not read this Oracle data type"),
    }
}

pub(crate) fn column(info: &oracle::ColumnInfo) -> Column {
    let oracle_type = info.oracle_type();
    let (precision, scale) = match oracle_type {
        OracleType::Number(precision, scale) => (
            (*precision > 0).then_some(u32::from(*precision)),
            (*precision > 0).then_some(i32::from(*scale)),
        ),
        OracleType::Float(precision) => (Some(u32::from(*precision)), None),
        _ => (None, None),
    };
    Column {
        name: info.name().to_owned(),
        database_type: match oracle_type {
            OracleType::Xml => "XMLTYPE".into(),
            _ => oracle_type.to_string(),
        },
        precision,
        scale,
        timezone: None,
        nullable: Some(info.nullable()),
    }
}

pub(crate) fn decimal_text(text: &str) -> String {
    let (sign, digits) = text
        .strip_prefix('-')
        .map_or(("", text), |digits| ("-", digits));
    if digits.starts_with('.') {
        format!("{sign}0{digits}")
    } else {
        text.to_owned()
    }
}

pub(crate) fn number(text: &str) -> Value {
    if !text.contains(['.', 'e', 'E'])
        && let Ok(integer) = text.parse::<i64>()
    {
        Value::Integer(integer)
    } else {
        Value::Decimal(decimal_text(text))
    }
}

fn unavailable(database_type: &str, reason: String) -> Value {
    Value::Unavailable {
        database_type: database_type.to_owned(),
        reason,
    }
}

pub(crate) fn cell(kind: &Kind, database_type: &str, value: &oracle::SqlValue) -> Value {
    match value.is_null() {
        Ok(true) => return Value::Null,
        Ok(false) => {}
        Err(error) => return unavailable(database_type, error.to_string()),
    }
    let decoded = match kind {
        Kind::Integer | Kind::Number => value.get::<String>().map(|text| number(&text)),
        Kind::Decimal => value
            .get::<String>()
            .map(|text| Value::Decimal(decimal_text(&text))),
        Kind::SingleReal => value
            .get::<f32>()
            .map(|value| Value::Real(single_as_double(value))),
        Kind::Real => value.get::<f64>().map(Value::Real),
        Kind::Bool => value.get::<bool>().map(Value::Bool),
        Kind::Text => value.get::<String>().map(Value::Text),
        Kind::Timestamp => value.get::<String>().map(Value::Timestamp),
        Kind::Binary => value.get::<Vec<u8>>().map(Value::Binary),
        Kind::Json => value.get::<String>().map(Value::Json),
        Kind::Unavailable(reason) => return unavailable(database_type, (*reason).to_owned()),
    };
    decoded.unwrap_or_else(|error| unavailable(database_type, error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_integers_exact_and_decimals_as_text() {
        assert_eq!(number("17"), Value::Integer(17));
        assert_eq!(
            number("-9007199254740993"),
            Value::Integer(-9007199254740993)
        );
        assert_eq!(
            number("12345678901234567890"),
            Value::Decimal("12345678901234567890".into())
        );
        assert_eq!(number("1.5"), Value::Decimal("1.5".into()));
        assert_eq!(number(".5"), Value::Decimal("0.5".into()));
        assert_eq!(number("-.25"), Value::Decimal("-0.25".into()));
        assert_eq!(number("1E+40"), Value::Decimal("1E+40".into()));
    }

    #[test]
    fn oracle_types_select_a_value_kind() {
        assert_eq!(kind(&OracleType::Number(10, 0)), Kind::Integer);
        assert_eq!(kind(&OracleType::Number(19, 0)), Kind::Number);
        assert_eq!(kind(&OracleType::Number(0, -127)), Kind::Number);
        assert_eq!(kind(&OracleType::Number(10, 2)), Kind::Decimal);
        assert_eq!(kind(&OracleType::Float(126)), Kind::Decimal);
        assert_eq!(kind(&OracleType::BinaryDouble), Kind::Real);
        assert_eq!(kind(&OracleType::Varchar2(20)), Kind::Text);
        assert_eq!(kind(&OracleType::CLOB), Kind::Text);
        assert_eq!(kind(&OracleType::Date), Kind::Timestamp);
        assert_eq!(kind(&OracleType::TimestampTZ(6)), Kind::Timestamp);
        assert_eq!(kind(&OracleType::BLOB), Kind::Binary);
        assert_eq!(kind(&OracleType::Raw(16)), Kind::Binary);
        assert_eq!(kind(&OracleType::Json), Kind::Json);
        assert!(matches!(kind(&OracleType::BFILE), Kind::Unavailable(_)));
    }
}
