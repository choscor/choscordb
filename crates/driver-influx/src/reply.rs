use choscordb_driver_api::{Column, DriverError, ErrorKind, Result, Row, Value};
use choscordb_nosql::{Endpoint, HttpReply, TIME};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::Value as Json;
use std::{collections::BTreeMap, fmt};

const MAX_REASON: usize = 2_000;

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    results: Vec<Statement>,
    error: Option<String>,
}

#[derive(Default, Deserialize)]
pub(crate) struct Statement {
    #[serde(default)]
    pub(crate) series: Vec<Series>,
    #[serde(default)]
    pub(crate) messages: Vec<Message>,
    #[serde(default)]
    pub(crate) partial: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Message {
    pub(crate) text: String,
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct Series {
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) tags: BTreeMap<String, String>,
    pub(crate) columns: Vec<String>,
    #[serde(default)]
    pub(crate) values: Vec<Vec<Json>>,
    #[serde(default)]
    pub(crate) partial: bool,
}

pub(crate) struct Table {
    pub(crate) columns: Vec<Column>,
    pub(crate) rows: Vec<Row>,
}

pub(crate) struct Record(Vec<(String, Json)>);

impl<'de> Deserialize<'de> for Record {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Record;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a row")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Record, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Record(fields))
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

const DATABASE_MISSING: &str = "database name required";
const NO_DATABASE: &str = "This connection has no open database. Choose one with Database > Switch database, then run the query again.";

pub(crate) fn failure(reply: &HttpReply) -> DriverError {
    let kind = match reply.status {
        401 | 403 => ErrorKind::Authentication,
        408 | 504 => ErrorKind::Timeout,
        413 => ErrorKind::ResourceLimit,
        _ => ErrorKind::Query,
    };
    let text = String::from_utf8_lossy(&reply.body);
    let reason = serde_json::from_str::<Json>(&text)
        .ok()
        .and_then(|body| {
            ["message", "error"]
                .iter()
                .find_map(|field| Some(body.get(field)?.as_str()?.to_owned()))
        })
        .unwrap_or_else(|| text.trim().chars().take(MAX_REASON).collect());
    let message = match (reason.is_empty(), kind) {
        (false, _) if reason.to_lowercase().contains(DATABASE_MISSING) => NO_DATABASE.into(),
        (false, _) => reason,
        (true, ErrorKind::Authentication) => {
            "The server refused the username, the password or the token.".into()
        }
        (true, _) => format!("The server answered with HTTP status {}.", reply.status),
    };
    DriverError::new(kind, message).with_code(reply.status.to_string())
}

pub(crate) fn json<'a, T: Deserialize<'a>>(endpoint: &Endpoint, reply: &'a HttpReply) -> Result<T> {
    serde_json::from_slice(&reply.body).map_err(|_| endpoint.unreadable())
}

pub(crate) fn statements(endpoint: &Endpoint, reply: &HttpReply) -> Result<Vec<Statement>> {
    let mut found: Reply = json(endpoint, reply)?;
    let failed = found
        .error
        .take()
        .or_else(|| found.results.iter_mut().find_map(|one| one.error.take()));
    match failed {
        Some(message) => Err(DriverError::new(ErrorKind::Query, message)),
        None => Ok(found.results),
    }
}

fn column(name: &str, database_type: &str) -> Column {
    Column {
        name: name.into(),
        database_type: database_type.into(),
        precision: None,
        scale: None,
        timezone: (database_type == "timestamp").then(|| "UTC".into()),
        nullable: Some(name != TIME),
    }
}

pub(crate) fn value(found: Json, database_type: &str) -> Value {
    match found {
        Json::Null => Value::Null,
        Json::Bool(value) => Value::Bool(value),
        Json::Number(number) => {
            let real = database_type.to_ascii_lowercase().starts_with("float");
            match (number.as_i64(), number.as_f64()) {
                (Some(whole), _) if !real => Value::Integer(whole),
                (None, _) if number.is_u64() && !real => Value::Decimal(number.to_string()),
                (_, Some(value)) => Value::Real(value),
                _ => Value::Decimal(number.to_string()),
            }
        }
        Json::String(text) if database_type.to_ascii_lowercase().starts_with("timestamp") => {
            Value::Timestamp(text)
        }
        Json::String(text) => Value::Text(text),
        nested => Value::Json(nested.to_string()),
    }
}

fn database_type(name: &str, values: &[Vec<Json>], index: usize) -> &'static str {
    let mut kind = "";
    for found in values.iter().filter_map(|row| row.get(index)) {
        match found {
            Json::Null => {}
            Json::Bool(_) => return "boolean",
            Json::String(_) if name == TIME => return "timestamp",
            Json::String(_) => return "string",
            Json::Number(number) if number.is_f64() => return "float",
            Json::Number(_) => kind = "number",
            _ => return "json",
        }
    }
    kind
}

fn same_shape(left: &Series, right: &Series) -> bool {
    left.columns == right.columns && left.tags.keys().eq(right.tags.keys())
}

fn table(group: &[Series]) -> Option<Table> {
    let first = group.first()?;
    let named = group.iter().any(|series| series.name != first.name);
    let values: Vec<Vec<Json>> = group
        .iter()
        .flat_map(|series| series.values.iter().cloned())
        .collect();
    let kinds: Vec<_> = first
        .columns
        .iter()
        .enumerate()
        .map(|(index, name)| database_type(name, &values, index))
        .collect();
    let mut columns = Vec::new();
    if named {
        columns.push(column("measurement", "string"));
    }
    columns.extend(first.tags.keys().map(|tag| column(tag, "tag")));
    columns.extend(
        first
            .columns
            .iter()
            .zip(&kinds)
            .map(|(name, kind)| column(name, kind)),
    );
    let mut rows = Vec::with_capacity(values.len());
    let mut values = values.into_iter();
    for series in group {
        for row in values.by_ref().take(series.values.len()) {
            let mut shown = Vec::with_capacity(columns.len());
            if named {
                shown.push(Value::Text(series.name.clone()));
            }
            shown.extend(series.tags.values().map(|tag| Value::Text(tag.clone())));
            shown.extend(
                row.into_iter()
                    .zip(&kinds)
                    .map(|(found, kind)| value(found, kind)),
            );
            rows.push(shown);
        }
    }
    Some(Table { columns, rows })
}

pub(crate) fn tables(series: &[Series]) -> Vec<Table> {
    series.chunk_by(same_shape).filter_map(table).collect()
}

pub(crate) fn typed(columns: &[(String, String)], records: Vec<Record>) -> Table {
    let kind = |kind: &str| match kind.split_once('(') {
        Some(("Dictionary", _)) => "string".to_owned(),
        _ => kind.to_owned(),
    };
    let columns: Vec<_> = columns
        .iter()
        .map(|(name, database_type)| {
            let database_type = kind(database_type);
            let mut shown = column(name, &database_type);
            shown.nullable = None;
            shown.timezone = database_type.starts_with("Timestamp").then(|| "UTC".into());
            shown
        })
        .collect();
    let rows = records
        .into_iter()
        .map(|Record(mut fields)| {
            columns
                .iter()
                .map(|column| {
                    fields
                        .iter_mut()
                        .find(|(name, _)| *name == column.name)
                        .map_or(Value::Null, |(_, found)| {
                            value(std::mem::take(found), &column.database_type)
                        })
                })
                .collect()
        })
        .collect();
    Table { columns, rows }
}

pub(crate) fn untyped(records: Vec<Record>) -> Table {
    let mut names: Vec<String> = Vec::new();
    for Record(fields) in &records {
        let mut place = 0;
        for (name, _) in fields {
            match names.iter().position(|known| known == name) {
                Some(known) => place = known + 1,
                None => {
                    names.insert(place, name.clone());
                    place += 1;
                }
            }
        }
    }
    let columns: Vec<_> = names
        .into_iter()
        .map(|name| (name, String::new()))
        .collect();
    typed(&columns, records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(text: &str) -> Vec<Series> {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn grouped_series_become_one_table_with_the_tags_as_columns() {
        let found = tables(&series(
            r#"[{"name":"cpu","tags":{"host":"a"},"columns":["time","mean"],"values":[["2024-01-01T00:00:00Z",1]]},
                {"name":"cpu","tags":{"host":"b"},"columns":["time","mean"],"values":[["2024-01-01T00:00:00Z",2.5]]}]"#,
        ));
        assert_eq!(found.len(), 1);
        let names: Vec<_> = found[0].columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["host", "time", "mean"]);
        assert_eq!(
            found[0].rows,
            [
                [
                    Value::Text("a".into()),
                    Value::Timestamp("2024-01-01T00:00:00Z".into()),
                    Value::Real(1.0)
                ],
                [
                    Value::Text("b".into()),
                    Value::Timestamp("2024-01-01T00:00:00Z".into()),
                    Value::Real(2.5)
                ],
            ]
        );
    }

    #[test]
    fn series_of_different_measurements_show_the_measurement() {
        let found = tables(&series(
            r#"[{"name":"cpu","columns":["tagKey"],"values":[["host"]]},
                {"name":"disk","columns":["tagKey"],"values":[["path"]]},
                {"name":"disk","columns":["time","n"],"values":[["x",18446744073709551615]]}]"#,
        ));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].columns[0].name, "measurement");
        assert_eq!(found[0].rows[1][0], Value::Text("disk".into()));
        assert_eq!(
            found[1].rows[0][1],
            Value::Decimal("18446744073709551615".into())
        );
    }

    #[test]
    fn a_missing_field_is_null_and_keeps_its_place() {
        let records: Vec<Record> =
            serde_json::from_str(r#"[{"a":1,"c":3},{"a":1,"b":2,"c":3}]"#).unwrap();
        let found = untyped(records);
        let names: Vec<_> = found.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert_eq!(found.rows[0][1], Value::Null);
    }
}
