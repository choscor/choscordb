use base64::{Engine, engine::general_purpose::STANDARD};
use bson::{
    Binary, Bson, DateTime, Document, Regex, Timestamp, Uuid, oid::ObjectId, spec::BinarySubtype,
};
use choscordb_driver_api::{Result, Value, lowercase_hex};
use choscordb_nosql::{FieldValue, error::invalid};
use choscordb_sql_language::MongoValue;

const YEAR_ZERO: i64 = -62_167_219_200_000;
const YEAR_TEN_THOUSAND: i64 = 253_402_300_800_000;

fn date_text(date: DateTime) -> Option<String> {
    (YEAR_ZERO..YEAR_TEN_THOUSAND)
        .contains(&date.timestamp_millis())
        .then(|| date.try_to_rfc3339_string().ok())
        .flatten()
}

fn json(value: &Bson) -> serde_json::Value {
    match value {
        Bson::Document(document) => document
            .iter()
            .map(|(name, value)| (name.clone(), json(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Bson::Array(values) => values.iter().map(json).collect(),
        Bson::Int64(number) if i32::try_from(*number).is_ok() => {
            serde_json::json!({ "$numberLong": number.to_string() })
        }
        Bson::DateTime(date) => match date_text(*date) {
            Some(text) => serde_json::json!({ "$date": text }),
            None => serde_json::json!({
                "$date": { "$numberLong": date.timestamp_millis().to_string() }
            }),
        },
        other => other.clone().into_relaxed_extjson(),
    }
}

pub(crate) fn json_text(value: &Bson) -> String {
    json(value).to_string()
}

pub(crate) fn shell_text(value: &Bson) -> String {
    choscordb_sql_language::mongo_value(&json(value))
}

fn fallback(text: String, kind: &str) -> Value {
    Value::FallbackText {
        text,
        database_type: kind.into(),
    }
}

fn binary(binary: Binary) -> FieldValue {
    let (kind, value) = match (
        binary.subtype,
        <[u8; 16]>::try_from(binary.bytes.as_slice()),
    ) {
        (BinarySubtype::Uuid, Ok(bytes)) => {
            ("uuid", Value::Uuid(Uuid::from_bytes(bytes).to_string()))
        }
        (BinarySubtype::Generic, _) => ("binData", Value::Binary(binary.bytes)),
        _ => ("binData", fallback(lowercase_hex(&binary.bytes), "binData")),
    };
    FieldValue { kind, value }
}

pub(crate) fn field_value(value: Bson) -> FieldValue {
    let (kind, value) = match value {
        Bson::Double(number) => ("double", Value::Real(number)),
        Bson::String(text) => ("string", Value::Text(text)),
        Bson::Document(_) => ("object", Value::Json(json_text(&value))),
        Bson::Array(_) => ("array", Value::Json(json_text(&value))),
        Bson::Boolean(flag) => ("bool", Value::Bool(flag)),
        Bson::Null | Bson::Undefined => ("null", Value::Null),
        Bson::Int32(number) => ("int", Value::Integer(number.into())),
        Bson::Int64(number) => ("long", Value::Integer(number)),
        Bson::Decimal128(number) => ("decimal", Value::Decimal(number.to_string())),
        Bson::ObjectId(id) => ("objectId", Value::Text(id.to_hex())),
        Bson::DateTime(date) => (
            "date",
            match date_text(date) {
                Some(text) => Value::Timestamp(text),
                None => fallback(date.timestamp_millis().to_string(), "date"),
            },
        ),
        Bson::Binary(bytes) => return binary(bytes),
        Bson::RegularExpression(_) => ("regex", fallback(json_text(&value), "regex")),
        Bson::JavaScriptCode(code) => ("javascript", fallback(code, "javascript")),
        Bson::JavaScriptCodeWithScope(_) => {
            ("javascript", fallback(json_text(&value), "javascript"))
        }
        Bson::Timestamp(_) => ("timestamp", fallback(json_text(&value), "timestamp")),
        Bson::Symbol(text) => ("symbol", fallback(text, "symbol")),
        Bson::MinKey => ("minKey", fallback("MinKey".into(), "minKey")),
        Bson::MaxKey => ("maxKey", fallback("MaxKey".into(), "maxKey")),
        Bson::DbPointer(_) => ("dbPointer", fallback(json_text(&value), "dbPointer")),
    };
    FieldValue { kind, value }
}

pub(crate) fn fields(document: Document) -> choscordb_nosql::Document {
    document
        .into_iter()
        .map(|(name, value)| (name, field_value(value)))
        .collect()
}

#[cfg(test)]
#[path = "value_tests.rs"]
mod tests;

fn date(text: &str) -> Option<DateTime> {
    let mut text = text.trim().replacen(' ', "T", 1);
    if text.len() == 10 {
        text.push_str("T00:00:00");
    }
    let time = text.get(11..)?;
    if !time.ends_with(['Z', 'z']) && !time.contains(['+', '-']) {
        text.push('Z');
    }
    DateTime::parse_rfc3339_str(&text).ok()
}

fn number(value: &MongoValue) -> Option<i64> {
    match value {
        MongoValue::Integer(number) => Some(*number),
        MongoValue::Double(number) if number.fract() == 0.0 && number.abs() < 9e15 => {
            Some(*number as i64)
        }
        MongoValue::Text(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn real(value: &MongoValue) -> Option<f64> {
    match value {
        MongoValue::Integer(number) => Some(*number as f64),
        MongoValue::Double(number) => Some(*number),
        MongoValue::Text(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn written(value: &MongoValue) -> Option<String> {
    match value {
        MongoValue::Text(text) => Some(text.trim().to_owned()),
        MongoValue::Integer(number) => Some(number.to_string()),
        MongoValue::Double(number) => Some(number.to_string()),
        _ => None,
    }
}

fn random_uuid() -> Bson {
    Bson::Binary(Uuid::new().into())
}

fn typed(name: &str, arguments: &[MongoValue]) -> Option<Bson> {
    use MongoValue as V;
    Some(match (name, arguments) {
        ("ObjectId", []) => Bson::ObjectId(ObjectId::new()),
        ("ObjectId", [V::Text(text)]) => Bson::ObjectId(ObjectId::parse_str(text).ok()?),
        ("ISODate" | "Date", []) => Bson::DateTime(DateTime::now()),
        ("ISODate" | "Date", [V::Text(text)]) => Bson::DateTime(date(text)?),
        ("ISODate" | "Date", [value]) => Bson::DateTime(DateTime::from_millis(number(value)?)),
        ("NumberInt" | "Int32", [value]) => Bson::Int32(number(value)?.try_into().ok()?),
        ("NumberLong" | "Long", [value]) => Bson::Int64(number(value)?),
        ("NumberDecimal" | "Decimal128", [value]) => {
            Bson::Decimal128(written(value)?.parse().ok()?)
        }
        ("Double", [value]) => Bson::Double(real(value)?),
        ("UUID", []) => random_uuid(),
        ("UUID", [V::Text(text)]) => Bson::Binary(Uuid::parse_str(text).ok()?.into()),
        ("BinData", [subtype, V::Text(text)]) => Bson::Binary(Binary {
            subtype: BinarySubtype::from(u8::try_from(number(subtype)?).ok()?),
            bytes: STANDARD.decode(text).ok()?,
        }),
        ("Timestamp", [time, increment]) => Bson::Timestamp(Timestamp {
            time: number(time)?.try_into().ok()?,
            increment: number(increment)?.try_into().ok()?,
        }),
        ("RegExp", [V::Text(pattern)]) => regex(pattern, "")?,
        ("RegExp", [V::Text(pattern), V::Text(options)]) => regex(pattern, options)?,
        ("Code", [V::Text(code)]) => Bson::JavaScriptCode(code.clone()),
        ("Symbol", [V::Text(text)]) => Bson::Symbol(text.clone()),
        ("MinKey", []) => Bson::MinKey,
        ("MaxKey", []) => Bson::MaxKey,
        _ => return None,
    })
}

fn regex(pattern: &str, options: &str) -> Option<Bson> {
    let options: String = options.chars().filter(|option| *option != 'g').collect();
    Some(Bson::RegularExpression(Regex {
        pattern: pattern.try_into().ok()?,
        options: options.try_into().ok()?,
    }))
}

pub(crate) fn bson(value: &MongoValue) -> Result<Bson> {
    Ok(match value {
        MongoValue::Null => Bson::Null,
        MongoValue::Bool(flag) => Bson::Boolean(*flag),
        MongoValue::Integer(number) => {
            i32::try_from(*number).map_or(Bson::Int64(*number), Bson::Int32)
        }
        MongoValue::Double(number) => Bson::Double(*number),
        MongoValue::Text(text) => Bson::String(text.clone()),
        MongoValue::Array(values) => Bson::Array(values.iter().map(bson).collect::<Result<_>>()?),
        MongoValue::Document(_) => Bson::Document(document(value)?),
        MongoValue::Regex { pattern, options } => regex(pattern, options)
            .ok_or_else(|| invalid("The regular expression is not correct."))?,
        MongoValue::Constructor { name, arguments } => typed(name, arguments).ok_or_else(|| {
            invalid(format!(
                "ChoscorDB cannot read the value of {name}(). Check its name and its value."
            ))
        })?,
    })
}

pub(crate) fn document(value: &MongoValue) -> Result<Document> {
    let MongoValue::Document(entries) = value else {
        return Err(invalid(
            "Write a document here, for example { name: \"value\" }.",
        ));
    };
    entries
        .iter()
        .map(|(name, value)| Ok((name.clone(), bson(value)?)))
        .collect()
}
