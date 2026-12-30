use super::lexer::word_character;
use serde_json::Value;

pub fn mongo_text(value: &str) -> String {
    Value::from(value).to_string()
}

pub(crate) fn field_name(name: &str) -> String {
    let plain = name.chars().all(word_character)
        && name.chars().next().is_some_and(|first| !first.is_numeric());
    if plain {
        name.to_owned()
    } else {
        mongo_text(name)
    }
}

pub fn mongo_collection(path: &[String]) -> String {
    match path {
        [database, names @ ..] if !names.is_empty() => format!(
            "db.getSiblingDB({}).getCollection({})",
            mongo_text(database),
            mongo_text(&names.join("."))
        ),
        _ => format!("db.getCollection({})", mongo_text(&path.concat())),
    }
}

fn wrapped(name: &str, value: &Value) -> Option<String> {
    Some(match (name, value) {
        ("$oid", Value::String(id)) => format!("ObjectId({})", mongo_text(id)),
        ("$date", Value::String(date)) => format!("ISODate({})", mongo_text(date)),
        ("$date", Value::Object(date)) => {
            format!("ISODate({})", date.get("$numberLong")?.as_str()?)
        }
        ("$numberLong", Value::String(number)) => format!("NumberLong({})", mongo_text(number)),
        ("$numberInt", Value::String(number)) => format!("NumberInt({})", mongo_text(number)),
        ("$numberDecimal", Value::String(number)) => {
            format!("NumberDecimal({})", mongo_text(number))
        }
        ("$numberDouble", Value::String(number)) => format!("Double({})", mongo_text(number)),
        ("$uuid", Value::String(id)) => format!("UUID({})", mongo_text(id)),
        ("$symbol", Value::String(name)) => format!("Symbol({})", mongo_text(name)),
        ("$code", Value::String(code)) => format!("Code({})", mongo_text(code)),
        ("$minKey", _) => "MinKey()".into(),
        ("$maxKey", _) => "MaxKey()".into(),
        ("$binary", Value::Object(binary)) => {
            let subtype = u8::from_str_radix(binary.get("subType")?.as_str()?, 16).ok()?;
            let bytes = binary.get("base64")?.as_str()?;
            format!("BinData({subtype}, {})", mongo_text(bytes))
        }
        ("$timestamp", Value::Object(time)) => {
            format!("Timestamp({}, {})", time.get("t")?, time.get("i")?)
        }
        ("$regularExpression", Value::Object(regex)) => format!(
            "RegExp({}, {})",
            mongo_text(regex.get("pattern")?.as_str()?),
            mongo_text(regex.get("options")?.as_str()?)
        ),
        _ => return None,
    })
}

pub(crate) fn real(value: f64) -> String {
    let text = Value::from(value);
    match text {
        Value::Null if value.is_nan() => "Double(\"NaN\")".into(),
        Value::Null if value > 0.0 => "Double(\"Infinity\")".into(),
        Value::Null => "Double(\"-Infinity\")".into(),
        text if value.fract() == 0.0 => format!("Double({text})"),
        text => text.to_string(),
    }
}

pub fn mongo_value(value: &Value) -> String {
    match value {
        Value::Array(values) => {
            let values: Vec<_> = values.iter().map(mongo_value).collect();
            format!("[{}]", values.join(", "))
        }
        Value::Object(entries) => {
            let mut fields = entries.iter();
            if let (Some((name, value)), None) = (fields.next(), fields.next())
                && let Some(shell) = wrapped(name, value)
            {
                return shell;
            }
            document(
                entries
                    .iter()
                    .map(|(name, value)| (name.as_str(), mongo_value(value))),
            )
        }
        Value::Number(number) if number.is_f64() => real(number.as_f64().unwrap_or(f64::NAN)),
        other => other.to_string(),
    }
}

pub(crate) fn document<'a>(fields: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let fields: Vec<_> = fields
        .into_iter()
        .map(|(name, value)| format!("{}: {value}", field_name(name)))
        .collect();
    if fields.is_empty() {
        "{}".into()
    } else {
        format!("{{ {} }}", fields.join(", "))
    }
}
