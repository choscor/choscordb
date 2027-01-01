use super::{
    language::{RedisCli, scan},
    words::redis_word,
};
use crate::nosql_edit::{EditLanguage, NosqlAction};
use choscordb_driver_api::{GridEditColumn, GridEditError, GridEditRow, GridTemporalKind, Value};

const SECONDS: &str = "Enter the number of seconds, for example 3600.";
const ALL_KEYS: &str = "*";

pub fn redis_database(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("db")?;
    (!digits.starts_with('+'))
        .then(|| digits.parse().ok())
        .flatten()
}

fn select(target: &[String]) -> Result<String, GridEditError> {
    target
        .first()
        .and_then(|name| redis_database(name))
        .map(|database| format!("SELECT {database}\n"))
        .ok_or(GridEditError::InvalidIdentifier)
}

fn bytes(value: &Value) -> Result<&[u8], GridEditError> {
    match value {
        Value::Text(text) => Ok(text.as_bytes()),
        Value::Binary(bytes) => Ok(bytes),
        Value::Null => Err(GridEditError::InvalidValue),
        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
            Err(GridEditError::DeferredParameter)
        }
        _ => Err(GridEditError::OpaqueParameter),
    }
}

fn word(value: &Value) -> Result<String, GridEditError> {
    bytes(value).map(redis_word)
}

fn seconds(value: &Value) -> Result<Option<i64>, GridEditError> {
    match value {
        Value::Null => Ok(None),
        Value::Integer(seconds) if *seconds > 0 => Ok(Some(*seconds)),
        _ => Err(GridEditError::InvalidValue),
    }
}

struct Field<'a> {
    original: &'a Value,
    current: &'a Value,
    changed: bool,
}

const NOTHING: Value = Value::Null;

fn field<'a>(columns: &[GridEditColumn], row: &'a GridEditRow, name: &str) -> Field<'a> {
    let index = columns.iter().position(|column| column.name == name);
    let cell = |cells: &'a [Value]| index.and_then(|index| cells.get(index)).unwrap_or(&NOTHING);
    let removed = index
        .and_then(|index| row.expressions.get(index).copied().flatten())
        .is_some();
    Field {
        original: cell(&row.original),
        current: if removed {
            &NOTHING
        } else {
            cell(&row.current)
        },
        changed: index.and_then(|index| row.touched.get(index)) == Some(&true),
    }
}

fn inserted(key: &Field<'_>, value: &Field<'_>, ttl: &Field<'_>) -> Result<String, GridEditError> {
    if *key.current == Value::Null {
        return Err(GridEditError::MissingKey);
    }
    let expires = seconds(ttl.current)?.map_or(String::new(), |seconds| format!(" EX {seconds}"));
    let written = match value.current {
        Value::Null => redis_word(b""),
        value => word(value)?,
    };
    Ok(format!("SET {} {written} NX{expires}", word(key.current)?))
}

fn updated(
    key: &Field<'_>,
    value: &Field<'_>,
    ttl: &Field<'_>,
) -> Result<Option<String>, GridEditError> {
    let name = word(key.original)?;
    if key.changed {
        if value.changed || ttl.changed {
            return Err(GridEditError::ColumnNotEditable);
        }
        return Ok(Some(format!("RENAMENX {name} {}", word(key.current)?)));
    }
    let expires = seconds(ttl.current);
    if value.changed {
        let life = match (ttl.changed, expires) {
            (false, _) => " KEEPTTL".to_owned(),
            (true, expires) => expires?.map_or(String::new(), |seconds| format!(" EX {seconds}")),
        };
        let before = bytes(value.original).map_err(|_| GridEditError::ColumnNotEditable)?;
        return Ok(Some(format!(
            "SET {name} {} IFEQ {}{life}",
            word(value.current)?,
            redis_word(before)
        )));
    }
    if ttl.changed {
        return Ok(Some(match expires? {
            Some(seconds) => format!("EXPIRE {name} {seconds}"),
            None => format!("PERSIST {name}"),
        }));
    }
    Ok(None)
}

impl EditLanguage for RedisCli {
    fn edit(
        &self,
        target: &[String],
        columns: &[GridEditColumn],
        row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError> {
        let select = select(target)?;
        let [key, value, ttl] = ["key", "value", "ttl"].map(|name| field(columns, row, name));
        let command = if row.deleted {
            Some(format!("DEL {}", word(key.original)?))
        } else if row.inserted {
            Some(inserted(&key, &value, &ttl)?)
        } else {
            updated(&key, &value, &ttl)?
        };
        Ok(command.map(|command| format!("{select}{command}")))
    }

    fn parse_value(&self, database_type: &str, text: &str) -> Result<Value, String> {
        match database_type {
            "seconds" => match text.trim().parse() {
                Ok(seconds) if seconds > 0 => Ok(Value::Integer(seconds)),
                _ => Err(SECONDS.into()),
            },
            _ => Ok(Value::Text(text.into())),
        }
    }

    fn date_time(&self, _database_type: &str) -> Option<GridTemporalKind> {
        None
    }

    fn text_type(&self, database_type: &str) -> bool {
        database_type != "seconds"
    }

    fn renames_keys(&self) -> bool {
        true
    }

    fn action(
        &self,
        action: NosqlAction<'_>,
        _view: bool,
        target: &[String],
    ) -> Result<String, &'static str> {
        const INVALID: &str = "The database name is not valid.";
        let select = select(target).map_err(|_| INVALID)?;
        let all = target.last().is_some_and(|pattern| pattern == ALL_KEYS);
        match action {
            NosqlAction::Empty if all => Ok(format!("{select}FLUSHDB")),
            NosqlAction::Empty => {
                Err("Only the group of all keys can be emptied. Delete the rows of this group.")
            }
            NosqlAction::Drop => {
                Err("A key group exists while it has keys. Delete its rows to remove it.")
            }
            NosqlAction::Rename(_) => Err("A key group has no name of its own. Rename its keys."),
            NosqlAction::Read { limit } => {
                Ok(format!("{select}{}", scan(target, limit.unwrap_or(1000))))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{nosql_editability, plan_nosql_edits};
    use choscordb_driver_api::{GridEditRequest, NosqlEngine};

    fn text(value: &str) -> Value {
        Value::Text(value.into())
    }

    fn plan(row: GridEditRow) -> Result<Vec<String>, GridEditError> {
        let column = |name: &str, kind: &str, key: bool, generated: bool| GridEditColumn {
            name: name.into(),
            result_name: name.into(),
            database_type: kind.into(),
            key,
            generated,
            enum_source_column: String::new(),
            enum_choices: Vec::new(),
        };
        let request = GridEditRequest {
            driver: NosqlEngine::Redis,
            qualified_name: "\"db2\".\"user:*\"".into(),
            parameter_style: String::new(),
            reason: String::new(),
            object_read_only: false,
            columns: vec![
                column("key", "string", true, false),
                column("type", "string", false, true),
                column("ttl", "seconds", false, false),
                column("value", "string", false, false),
            ],
            rows: vec![row],
        };
        assert!(nosql_editability(&request).can_delete);
        plan_nosql_edits(&request).map(|plan| {
            plan.statements
                .into_iter()
                .map(|planned| planned.statement.sql)
                .collect()
        })
    }

    fn row(original: [Value; 4], current: [Value; 4]) -> GridEditRow {
        GridEditRow {
            touched: original
                .iter()
                .zip(&current)
                .map(|(old, new)| old != new)
                .collect(),
            original: original.to_vec(),
            current: current.to_vec(),
            expressions: vec![None; 4],
            inserted: false,
            deleted: false,
        }
    }

    #[test]
    fn each_change_of_a_key_is_one_command_that_checks_the_old_value() {
        let old = || [text("a b"), text("string"), Value::Integer(9), text("1")];
        let value = [text("a b"), text("string"), Value::Integer(9), text("2")];
        let ttl = [text("a b"), text("string"), Value::Integer(60), text("1")];
        let both = [text("a b"), text("string"), Value::Null, text("2")];
        let forever = [text("a b"), text("string"), Value::Null, text("1")];
        let renamed = [text("c"), text("string"), Value::Integer(9), text("1")];
        for (current, command) in [
            (value, "SET \"a b\" 2 IFEQ 1 KEEPTTL"),
            (ttl, "EXPIRE \"a b\" 60"),
            (both, "SET \"a b\" 2 IFEQ 1"),
            (forever, "PERSIST \"a b\""),
            (renamed, "RENAMENX \"a b\" c"),
        ] {
            let written = plan(row(old(), current)).unwrap();
            assert_eq!(written, [format!("SELECT 2\n{command}")]);
        }
        let deleted = GridEditRow {
            deleted: true,
            ..row(old(), old())
        };
        assert_eq!(plan(deleted).unwrap(), ["SELECT 2\nDEL \"a b\""]);
        let new = GridEditRow {
            inserted: true,
            touched: vec![true, false, true, true],
            ..row(
                old(),
                [text("k"), Value::Null, Value::Integer(5), text("v")],
            )
        };
        assert_eq!(plan(new).unwrap(), ["SELECT 2\nSET k v NX EX 5"]);
    }

    #[test]
    fn a_list_or_a_hash_is_not_written_as_text() {
        let list = Value::FallbackText {
            text: "[1]".into(),
            database_type: "list".into(),
        };
        let old = [text("k"), text("list"), Value::Null, list];
        let mut new = old.clone();
        new[3] = text("x");
        assert!(plan(row(old, new)).is_err());
    }
}
