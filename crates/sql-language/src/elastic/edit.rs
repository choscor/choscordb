use super::{
    language::{ElasticConsole, search},
    request::elastic_path,
};
use crate::nosql_edit::{EditLanguage, NosqlAction};
use choscordb_driver_api::{
    GridCellExpression, GridEditColumn, GridEditError, GridEditRow, GridTemporalKind, Value,
    parse_grid_edit_value_checked,
};
use serde_json::{Map, Value as Json, json};

const CHANGE: &str = "for (def was : params.was.entrySet()) { if (!Objects.equals(ctx._source[was.getKey()], was.getValue())) { ctx.op = 'none'; return; } } if (params.delete) { ctx.op = 'delete'; return; } ctx._source.putAll(params.set); for (def name : params.unset) { ctx._source.remove(name); }";
const OBJECT: &str = "Enter a JSON object, for example {\"name\": \"value\"}.";
const ARRAY: &str = "Enter a JSON array, for example [1, 2].";
const NO_RENAME: &str =
    "Elasticsearch cannot rename an index. Copy it with _reindex and delete the old index.";
const STREAM: &str = "Only indices support this action.";

fn json(value: &Value) -> Result<Json, GridEditError> {
    match value {
        Value::Null => Ok(Json::Null),
        Value::Bool(flag) => Ok((*flag).into()),
        Value::Integer(number) => Ok((*number).into()),
        Value::Real(number) => serde_json::Number::from_f64(*number)
            .map(Json::Number)
            .ok_or(GridEditError::InvalidValue),
        Value::Decimal(text) | Value::Json(text) => {
            serde_json::from_str(text).map_err(|_| GridEditError::InvalidValue)
        }
        Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text) => Ok(text.as_str().into()),
        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
            Err(GridEditError::DeferredParameter)
        }
        Value::Binary(_) | Value::FallbackText { .. } | Value::Unavailable { .. } => {
            Err(GridEditError::OpaqueParameter)
        }
    }
}

struct Change {
    set: Map<String, Json>,
    unset: Vec<String>,
    id: Option<String>,
}

fn id(value: &Value) -> Result<String, GridEditError> {
    match value {
        Value::Text(text) if !text.is_empty() => Ok(text.clone()),
        Value::Integer(number) => Ok(number.to_string()),
        _ => Err(GridEditError::InvalidValue),
    }
}

fn change(columns: &[GridEditColumn], row: &GridEditRow) -> Result<Change, GridEditError> {
    let mut change = Change {
        set: Map::new(),
        unset: Vec::new(),
        id: None,
    };
    for (index, ((column, current), touched)) in columns
        .iter()
        .zip(&row.current)
        .zip(&row.touched)
        .enumerate()
    {
        if !touched {
            continue;
        }
        match row.expressions.get(index).copied().flatten() {
            Some(GridCellExpression::Default) => {
                if !column.key {
                    change.unset.push(column.name.clone());
                }
            }
            Some(_) => return Err(GridEditError::InvalidValue),
            None if column.key && !row.inserted => return Err(GridEditError::ColumnNotEditable),
            None if column.key => change.id = Some(id(current)?),
            None => {
                change.set.insert(column.name.clone(), json(current)?);
            }
        }
    }
    Ok(change)
}

fn original(
    columns: &[GridEditColumn],
    row: &GridEditRow,
) -> Result<(String, Map<String, Json>), GridEditError> {
    let mut key = None;
    let mut was = Map::new();
    for (column, value) in columns.iter().zip(&row.original) {
        if column.key {
            key = Some(id(value).map_err(|_| GridEditError::UnsafeOriginal)?);
        } else if !column.generated && !column.name.is_empty() {
            match json(value) {
                Ok(value) => {
                    was.insert(column.name.clone(), value);
                }
                Err(GridEditError::OpaqueParameter) if !row.deleted => {}
                Err(GridEditError::OpaqueParameter) => return Err(GridEditError::OpaqueMatch),
                Err(_) => return Err(GridEditError::UnsafeOriginal),
            }
        }
    }
    key.map(|key| (key, was)).ok_or(GridEditError::OpaqueMatch)
}

fn index(target: &[String]) -> Result<String, GridEditError> {
    target
        .last()
        .map(|name| elastic_path(name))
        .ok_or(GridEditError::InvalidIdentifier)
}

impl EditLanguage for ElasticConsole {
    fn edit(
        &self,
        target: &[String],
        columns: &[GridEditColumn],
        row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError> {
        let index = index(target)?;
        let Change { set, unset, id } = change(columns, row)?;
        if row.inserted {
            let place = match id {
                Some(id) => format!("PUT /{index}/_create/{}", elastic_path(&id)),
                None => format!("POST /{index}/_doc"),
            };
            return Ok(Some(format!("{place}?refresh=true\n{}", Json::Object(set))));
        }
        if !row.deleted && set.is_empty() && unset.is_empty() {
            return Ok(None);
        }
        let (key, was) = original(columns, row)?;
        let params = if row.deleted {
            json!({ "was": was, "delete": true })
        } else {
            json!({ "was": was, "delete": false, "set": set, "unset": unset })
        };
        let script = json!({ "script": { "source": CHANGE, "params": params } });
        Ok(Some(format!(
            "POST /{index}/_update/{}?refresh=true\n{script}",
            elastic_path(&key)
        )))
    }

    fn parse_value(&self, database_type: &str, text: &str) -> Result<Value, String> {
        let shaped = |valid: fn(&Json) -> bool, message: &str| {
            serde_json::from_str::<Json>(text)
                .ok()
                .filter(valid)
                .map(|_| Value::Json(text.into()))
                .ok_or_else(|| message.to_owned())
        };
        match database_type {
            "long" => parse_grid_edit_value_checked("bigint", text),
            "double" => parse_grid_edit_value_checked("real", text),
            "boolean" => parse_grid_edit_value_checked("bool", text),
            "object" => shaped(Json::is_object, OBJECT),
            "array" => shaped(Json::is_array, ARRAY),
            _ => Ok(Value::Text(text.into())),
        }
    }

    fn date_time(&self, _database_type: &str) -> Option<GridTemporalKind> {
        None
    }

    fn text_type(&self, database_type: &str) -> bool {
        matches!(database_type, "string" | "null" | "")
    }

    fn action(
        &self,
        action: NosqlAction<'_>,
        view: bool,
        target: &[String],
    ) -> Result<String, &'static str> {
        let name = target.last().ok_or("The index name is not valid.")?;
        let path = elastic_path(name);
        match action {
            NosqlAction::Read { limit } => Ok(search(name, limit)),
            _ if view => Err(STREAM),
            NosqlAction::Drop => Ok(format!("DELETE /{path}")),
            NosqlAction::Empty => Ok(format!(
                "POST /{path}/_delete_by_query?refresh=true\n{{\"query\": {{\"match_all\": {{}}}}}}"
            )),
            NosqlAction::Rename(_) => Err(NO_RENAME),
        }
    }
}
