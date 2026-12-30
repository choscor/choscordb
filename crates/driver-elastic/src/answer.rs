use choscordb_driver_api::{Column, DriverError, ErrorKind, Result, Row, Value};
use choscordb_nosql::{Document, Endpoint, FieldValue, HttpReply};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json};

const MAX_REASON: usize = 2_000;

pub(crate) fn parsed<T: DeserializeOwned>(endpoint: &Endpoint, reply: &HttpReply) -> Result<T> {
    serde_json::from_slice(&reply.body).map_err(|_| endpoint.unreadable())
}

fn reason(error: &Json) -> Option<String> {
    let text = |error: &Json| Some(error.get("reason")?.as_str()?.to_owned());
    let mut message = error.as_str().map(str::to_owned).or_else(|| text(error))?;
    let mut deeper = error
        .get("failed_shards")
        .and_then(|shards| shards.get(0)?.get("reason"))
        .or_else(|| error.get("caused_by"));
    while let Some(cause) = deeper {
        if let Some(more) = text(cause).filter(|more| !message.contains(more.as_str())) {
            message = format!("{message}: {more}");
        }
        deeper = cause.get("caused_by");
    }
    Some(message)
}

pub(crate) fn failure(reply: &HttpReply) -> DriverError {
    let kind = match reply.status {
        401 => ErrorKind::Authentication,
        408 | 504 => ErrorKind::Timeout,
        413 | 429 => ErrorKind::ResourceLimit,
        _ => ErrorKind::Query,
    };
    let body: Option<Json> = serde_json::from_slice(&reply.body).ok();
    let message = body
        .as_ref()
        .and_then(|body| {
            reason(body.get("error")?).or_else(|| Some(body.get("message")?.as_str()?.to_owned()))
        })
        .or_else(|| {
            let result = body.as_ref()?.get("result")?.as_str()?;
            Some(match result {
                "not_found" => "The document does not exist.".to_owned(),
                other => format!("The server answered {other}."),
            })
        })
        .unwrap_or_else(|| {
            let text = String::from_utf8_lossy(&reply.body);
            let text: String = text.trim().chars().take(MAX_REASON).collect();
            if text.is_empty() || body.is_some() {
                format!("The server answered with HTTP status {}.", reply.status)
            } else {
                text
            }
        });
    DriverError::new(kind, message).with_code(reply.status.to_string())
}

pub(crate) fn field(value: Json) -> FieldValue {
    let (kind, value) = match value {
        Json::Null => ("null", Value::Null),
        Json::Bool(flag) => ("boolean", Value::Bool(flag)),
        Json::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(whole), _) => ("long", Value::Integer(whole)),
            (None, Some(real)) if number.is_f64() => ("double", Value::Real(real)),
            _ => ("unsigned_long", Value::Decimal(number.to_string())),
        },
        Json::String(text) => ("string", Value::Text(text)),
        Json::Array(_) => ("array", Value::Json(value.to_string())),
        Json::Object(_) => ("object", Value::Json(value.to_string())),
    };
    FieldValue { kind, value }
}

pub(crate) fn document(fields: Map<String, Json>) -> Document {
    fields
        .into_iter()
        .map(|(name, value)| (name, field(value)))
        .collect()
}

pub(crate) fn hit(mut hit: Json, index: bool) -> Option<Document> {
    let hit = hit.as_object_mut()?;
    let mut fields = Map::new();
    fields.insert("_id".into(), hit.remove("_id")?);
    if index {
        fields.insert("_index".into(), hit.remove("_index")?);
    }
    for part in ["_source", "fields"] {
        if let Some(Json::Object(found)) = hit.remove(part) {
            for (name, value) in found {
                fields.entry(name).or_insert(value);
            }
        }
    }
    Some(document(fields))
}

pub(crate) fn column(name: &str, database_type: &str) -> Column {
    Column {
        name: name.into(),
        database_type: database_type.into(),
        precision: None,
        scale: None,
        timezone: None,
        nullable: None,
    }
}

pub(crate) fn table(answer: &mut Json) -> Option<(Vec<Column>, Vec<Row>)> {
    let columns = answer
        .get("columns")?
        .as_array()?
        .iter()
        .map(|found| {
            Some(column(
                found.get("name")?.as_str()?,
                found.get("type")?.as_str()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    let rows = ["rows", "values"]
        .iter()
        .find_map(|part| match answer.get_mut(part)?.take() {
            Json::Array(rows) => Some(rows),
            _ => None,
        })?
        .into_iter()
        .map(|row| match row {
            Json::Array(cells) => Some(cells.into_iter().map(|cell| field(cell).value).collect()),
            _ => None,
        })
        .collect::<Option<Vec<Row>>>()?;
    Some((columns, rows))
}

fn flattened(bucket: Map<String, Json>) -> Document {
    let mut fields = Map::new();
    for (name, value) in bucket {
        match value {
            Json::Object(mut inner) if inner.len() == 1 && inner.contains_key("value") => {
                fields.insert(name, inner.remove("value").unwrap_or_default());
            }
            other => {
                fields.insert(name, other);
            }
        }
    }
    document(fields)
}

pub(crate) fn aggregation(name: &str, found: Json) -> Vec<Document> {
    let Json::Object(mut found) = found else {
        return Vec::new();
    };
    match found.remove("buckets") {
        Some(Json::Array(buckets)) => buckets
            .into_iter()
            .filter_map(|bucket| match bucket {
                Json::Object(bucket) => Some(flattened(bucket)),
                _ => None,
            })
            .collect(),
        Some(Json::Object(buckets)) => buckets
            .into_iter()
            .filter_map(|(key, bucket)| match bucket {
                Json::Object(bucket) => {
                    let mut fields = Map::from_iter([("key".to_owned(), Json::String(key))]);
                    fields.extend(bucket);
                    Some(flattened(fields))
                }
                _ => None,
            })
            .collect(),
        _ => {
            let mut fields = Map::from_iter([("aggregation".to_owned(), name.into())]);
            fields.extend(found);
            vec![document(fields)]
        }
    }
}

pub(crate) fn affected(answer: &Json) -> Option<u64> {
    let count = |name: &str| answer.get(name).and_then(Json::as_u64);
    if let Some(items) = answer.get("items").and_then(Json::as_array) {
        return Some(items.len() as u64);
    }
    match answer.get("result").and_then(Json::as_str) {
        Some("noop" | "not_found") => return Some(0),
        Some(_) => return Some(1),
        None => {}
    }
    answer.get("total")?;
    let changed = ["created", "updated", "deleted"].map(count);
    changed
        .iter()
        .any(Option::is_some)
        .then(|| changed.into_iter().flatten().sum())
}

pub(crate) fn partial_failure(answer: &Json) -> Option<DriverError> {
    let failed: Vec<&Json> = match (answer.get("items"), answer.get("failures")) {
        (Some(Json::Array(items)), _) => items
            .iter()
            .filter_map(|item| item.as_object()?.values().next()?.get("error"))
            .collect(),
        (_, Some(Json::Array(failures))) => failures
            .iter()
            .map(|failure| failure.get("cause").unwrap_or(failure))
            .collect(),
        _ => Vec::new(),
    };
    let first = reason(failed.first()?).unwrap_or_else(|| "no reason was given".into());
    Some(DriverError::new(
        ErrorKind::Query,
        format!(
            "{} of the documents failed and the other changes are saved. The first reason: {first}",
            failed.len()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn buckets_show_the_value_of_each_metric() {
        let rows = aggregation(
            "cities",
            json!({ "buckets": [{ "key": "Hue", "doc_count": 2, "total": { "value": 3.5 } }] }),
        );
        let found: Vec<_> = rows[0]
            .iter()
            .map(|(name, field)| (name.as_str(), field.value.clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("key", Value::Text("Hue".into())),
                ("doc_count", Value::Integer(2)),
                ("total", Value::Real(3.5)),
            ]
        );
    }

    #[test]
    fn a_bulk_request_with_a_failed_item_is_a_failure() {
        let answer = json!({ "errors": true, "items": [
            { "index": { "status": 201 } },
            { "index": { "status": 400, "error": { "reason": "failed to parse", "caused_by": { "reason": "not a date" } } } }
        ] });
        let error = partial_failure(&answer).unwrap();
        assert!(error.message.starts_with("1 of the documents failed"));
        assert!(error.message.ends_with("failed to parse: not a date"));
        assert!(partial_failure(&json!({ "items": [{ "index": { "status": 201 } }] })).is_none());
    }
}
