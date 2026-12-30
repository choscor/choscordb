use crate::resp::{Reply, Request};
use choscordb_driver_api::{Column, Row, Value, lowercase_hex};
use choscordb_nosql::text_or_binary;

pub(crate) struct Shown {
    pub(crate) columns: Vec<Column>,
    pub(crate) rows: Vec<Row>,
    pub(crate) next: Option<String>,
}

pub(crate) fn text(reply: &Reply) -> String {
    match reply {
        Reply::Null => String::new(),
        Reply::Status(text) | Reply::Failure(text) | Reply::Number(text) => text.clone(),
        Reply::Integer(number) => number.to_string(),
        Reply::Real(number) => choscordb_driver_api::real_text(*number),
        Reply::Bool(flag) => flag.to_string(),
        Reply::Text(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => lowercase_hex(bytes),
        },
        Reply::List(_) | Reply::Map(_) => json(reply).to_string(),
    }
}

pub(crate) fn json(reply: &Reply) -> serde_json::Value {
    match reply {
        Reply::Null => serde_json::Value::Null,
        Reply::Integer(number) => (*number).into(),
        Reply::Real(number) if number.is_finite() => (*number).into(),
        Reply::Bool(flag) => (*flag).into(),
        Reply::List(items) => items.iter().map(json).collect(),
        Reply::Map(pairs) => serde_json::Value::Object(
            pairs
                .iter()
                .map(|(key, value)| (text(key), json(value)))
                .collect(),
        ),
        other => text(other).into(),
    }
}

fn cell(reply: Reply) -> Value {
    match reply {
        Reply::Null => Value::Null,
        Reply::Status(text) => Value::Text(text),
        Reply::Failure(text) => Value::FallbackText {
            text,
            database_type: "error".into(),
        },
        Reply::Integer(number) => Value::Integer(number),
        Reply::Real(number) => Value::Real(number),
        Reply::Bool(flag) => Value::Bool(flag),
        Reply::Text(bytes) => text_or_binary(bytes),
        Reply::Number(text) => Value::Decimal(text),
        Reply::List(_) | Reply::Map(_) => Value::Json(json(&reply).to_string()),
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Integer(_) => "integer",
        Value::Real(_) => "double",
        Value::Bool(_) => "boolean",
        Value::Decimal(_) => "decimal",
        Value::Json(_) => "json",
        Value::Binary(_) => "binary",
        Value::FallbackText { .. } => "error",
        _ => "string",
    }
}

fn columns(names: &[&str], rows: &[Row]) -> Vec<Column> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let mut kinds = rows
                .iter()
                .filter_map(|row| row.get(index))
                .map(kind)
                .filter(|kind| *kind != "null");
            let first = kinds.next().unwrap_or("string");
            Column {
                name: (*name).into(),
                database_type: if kinds.all(|kind| kind == first) {
                    first.into()
                } else {
                    "mixed".into()
                },
                precision: None,
                scale: None,
                timezone: None,
                nullable: None,
            }
        })
        .collect()
}

fn table(names: &[&str], rows: Vec<Row>) -> Shown {
    Shown {
        columns: columns(names, &rows),
        rows,
        next: None,
    }
}

fn pairs(names: [&str; 2], items: Vec<Reply>) -> Shown {
    let mut items = items.into_iter();
    let mut rows = Vec::new();
    while let Some(first) = items.next() {
        rows.push(vec![cell(first), items.next().map_or(Value::Null, cell)]);
    }
    table(&names, rows)
}

fn two(reply: &Reply) -> bool {
    matches!(reply, Reply::List(pair) if pair.len() == 2)
}

fn list(name: &str, items: Vec<Reply>) -> Shown {
    let names = match name {
        "XRANGE" | "XREVRANGE" => Some(["id", "fields"]),
        _ if name.starts_with('Z') => Some(["member", "score"]),
        _ => None,
    };
    if let Some(names) = names.filter(|_| !items.is_empty() && items.iter().all(two)) {
        let rows = items
            .into_iter()
            .map(|item| match item {
                Reply::List(pair) => pair.into_iter().map(cell).collect(),
                other => vec![cell(other), Value::Null],
            })
            .collect();
        return table(&names, rows);
    }
    table(
        &["value"],
        items.into_iter().map(|item| vec![cell(item)]).collect(),
    )
}

fn information(text: &str) -> Shown {
    let mut section = "";
    let mut rows = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix('#') {
            section = title.trim();
        } else if let Some((name, value)) = line.split_once(':') {
            rows.push(
                [section, name, value]
                    .map(|part| Value::Text(part.to_owned()))
                    .to_vec(),
            );
        }
    }
    table(&["section", "name", "value"], rows)
}

fn scanned(name: &str, items: Vec<Reply>) -> Shown {
    let mut parts = items.into_iter();
    let cursor = parts
        .next()
        .map_or_else(String::new, |cursor| text(&cursor));
    let found = match parts.next() {
        Some(Reply::List(found)) => found,
        _ => Vec::new(),
    };
    let shown = match name {
        "HSCAN" => pairs(["field", "value"], found),
        "ZSCAN" => pairs(["member", "score"], found),
        "SCAN" => table(
            &["key"],
            found.into_iter().map(|key| vec![cell(key)]).collect(),
        ),
        _ => list(name, found),
    };
    Shown {
        next: Some(cursor).filter(|cursor| cursor != "0"),
        ..shown
    }
}

pub(crate) fn show(name: &str, command: &Request, reply: Reply) -> Shown {
    let unpaired = command
        .iter()
        .any(|word| word.eq_ignore_ascii_case(b"NOVALUES"));
    match reply {
        Reply::List(items) if name.ends_with("SCAN") && items.len() == 2 && !unpaired => {
            scanned(name, items)
        }
        Reply::List(items) if name == "HGETALL" => pairs(["field", "value"], items),
        Reply::List(items) => list(name, items),
        Reply::Map(entries) => table(
            &["field", "value"],
            entries
                .into_iter()
                .map(|(key, value)| vec![cell(key), cell(value)])
                .collect(),
        ),
        Reply::Text(text) if name == "INFO" => information(&String::from_utf8_lossy(&text)),
        reply => table(&["result"], vec![vec![cell(reply)]]),
    }
}
