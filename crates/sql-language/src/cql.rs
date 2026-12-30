use crate::{
    SqlDialect,
    format::{Kind, Token, lex},
    nosql_edit::{EditLanguage, NosqlAction},
    reads_only::{code_tokens, ends_statement},
    templates::qualified_name,
};
use choscordb_driver_api::{
    GridCellExpression, GridEditColumn, GridEditError, GridEditRow, GridTemporalKind,
    MAX_GRID_BINARY_BYTES, Value, parse_grid_edit_value_checked,
};

pub(crate) const ORDINARY_STARTS: [&str; 11] = [
    "SELECT",
    "INSERT",
    "UPDATE",
    "DELETE",
    "BEGIN",
    "CREATE",
    "USE",
    "DESCRIBE",
    "DESC",
    "LIST",
    "CONSISTENCY",
];
const AFTER_LIMIT: [&str; 3] = ["ALLOW", "BYPASS", "USING"];
const INET: &str = "Enter an IP address, for example 192.168.0.1.";
const DURATION: &str = "Enter a duration, for example 1h30m or 2mo10d.";
const BLOB: &str = "Enter 0x and then pairs of hexadecimal digits, for example 0x00ff.";
const DATE: &str = "Enter a date, for example 2024-01-31.";
const TIME: &str = "Enter a time, for example 15:30:00.";
const TIMESTAMP: &str = "Enter a date and a time, for example 2024-01-31 15:30:00+0000.";
const UUID: &str = "Enter a UUID, for example 123e4567-e89b-12d3-a456-426614174000.";
const WHOLE: &str = "Enter a whole number.";
const JSON: &str = "Enter the value as JSON, for example [1, 2] or {\"name\": \"value\"}.";
const UNITS: [&str; 10] = ["ms", "us", "µs", "ns", "mo", "y", "w", "d", "h", "m"];

pub(crate) struct Cql;

pub(crate) fn comment(bytes: &[u8], at: usize) -> bool {
    bytes.get(at..).is_some_and(|rest| rest.starts_with(b"//"))
}

pub(crate) fn after_limit(word: &str) -> bool {
    AFTER_LIMIT.contains(&word)
}

pub(crate) fn limit_position(statement: &[(usize, String)]) -> Option<usize> {
    statement.iter().enumerate().position(|(index, (_, word))| {
        let before = index
            .checked_sub(1)
            .and_then(|before| statement.get(before));
        word == "LIMIT" && before.is_none_or(|(_, word)| word != "PARTITION")
    })
}

fn words<'a, 'b>(tokens: &'a [Token<'b>]) -> Vec<&'a Token<'b>> {
    code_tokens(tokens)
        .into_iter()
        .filter(|token| !ends_statement(token))
        .collect()
}

fn is_word(token: &Token<'_>, word: &str) -> bool {
    token.kind == Kind::Word && token.text.eq_ignore_ascii_case(word)
}

pub fn cql_consistency(statement: &str) -> Option<&str> {
    let tokens = lex(statement, SqlDialect::Cql).ok()?;
    match words(&tokens).as_slice() {
        [name] if is_word(name, "CONSISTENCY") => Some(""),
        [name, level] if is_word(name, "CONSISTENCY") && level.kind == Kind::Word => {
            Some(level.text)
        }
        _ => None,
    }
}

pub fn cql_plain_select(statement: &str) -> bool {
    let Ok(tokens) = lex(statement, SqlDialect::Cql) else {
        return false;
    };
    let words = words(&tokens);
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    let columns: Vec<_> = rest
        .iter()
        .take_while(|token| !is_word(token, "FROM"))
        .collect();
    is_word(first, "SELECT")
        && !columns.is_empty()
        && !columns.iter().any(|token| {
            token.kind == Kind::Open
                || ["AS", "DISTINCT", "JSON"]
                    .iter()
                    .any(|word| is_word(token, word))
        })
        && !rest.iter().any(|token| is_word(token, "GROUP"))
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn literal(kind: &str, value: &Value) -> Result<String, GridEditError> {
    Ok(match value {
        Value::Null => "null".into(),
        Value::Bool(flag) => flag.to_string(),
        Value::Integer(number) => number.to_string(),
        Value::Real(number) if number.is_nan() => "NaN".into(),
        Value::Real(number) if number.is_infinite() => if *number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .into(),
        Value::Real(number) => number.to_string(),
        Value::Decimal(text) | Value::Uuid(text) => text.clone(),
        Value::Text(text) if kind == "duration" => text.clone(),
        Value::Text(text) | Value::Date(text) | Value::Time(text) | Value::Timestamp(text) => {
            quoted(text)
        }
        Value::Json(text) => format!("fromJson({})", quoted(text)),
        Value::Binary(bytes) if bytes.len() > MAX_GRID_BINARY_BYTES => {
            return Err(GridEditError::BinaryReviewLimit);
        }
        Value::Binary(bytes) => bytes.iter().fold("0x".to_owned(), |mut text, byte| {
            for digit in [byte >> 4, byte & 0x0F] {
                text.push(char::from_digit(digit.into(), 16).unwrap_or('0'));
            }
            text
        }),
        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
            return Err(GridEditError::DeferredParameter);
        }
        Value::FallbackText { .. } | Value::Unavailable { .. } => {
            return Err(GridEditError::OpaqueParameter);
        }
    })
}

fn written(
    column: &GridEditColumn,
    current: &Value,
    expression: Option<GridCellExpression>,
) -> Result<String, GridEditError> {
    let now = match (expression, column.database_type.as_str()) {
        (None, kind) => return literal(kind, current),
        (Some(GridCellExpression::Default), _) => return Ok("null".into()),
        (Some(_), "date") => "currentDate()",
        (Some(_), "time") => "currentTime()",
        (Some(_), _) => "currentTimestamp()",
    };
    Ok(now.into())
}

fn quoted_path(parts: &[String]) -> Result<String, GridEditError> {
    let parts: Vec<_> = parts.iter().map(String::as_str).collect();
    qualified_name(&parts).map_err(|_| GridEditError::InvalidIdentifier)
}

struct Cell<'a> {
    column: &'a GridEditColumn,
    name: String,
    original: &'a Value,
    changed: Option<String>,
}

fn cells<'a>(
    columns: &'a [GridEditColumn],
    row: &'a GridEditRow,
) -> Result<Vec<Cell<'a>>, GridEditError> {
    const NOTHING: Value = Value::Null;
    columns
        .iter()
        .enumerate()
        .filter(|(_, column)| !column.name.is_empty())
        .map(|(index, column)| {
            let current = row.current.get(index).unwrap_or(&NOTHING);
            let expression = row.expressions.get(index).copied().flatten();
            let changed = (row.touched.get(index) == Some(&true))
                .then(|| written(column, current, expression))
                .transpose()?;
            Ok(Cell {
                column,
                name: quoted_path(std::slice::from_ref(&column.name))?,
                original: row.original.get(index).unwrap_or(&NOTHING),
                changed,
            })
        })
        .collect()
}

fn compared(cell: &Cell<'_>) -> Result<String, GridEditError> {
    literal(&cell.column.database_type, cell.original)
        .map(|before| format!("{} = {before}", cell.name))
        .map_err(|_| GridEditError::UnsafeOriginal)
}

fn key(cells: &[Cell<'_>]) -> Result<String, GridEditError> {
    let parts = cells
        .iter()
        .filter(|cell| cell.column.key)
        .map(compared)
        .collect::<Result<Vec<_>, _>>()?;
    if parts.is_empty() {
        return Err(GridEditError::OpaqueMatch);
    }
    Ok(parts.join(" AND "))
}

fn inserted(table: &str, cells: &[Cell<'_>]) -> Result<String, GridEditError> {
    let (names, values): (Vec<_>, Vec<_>) = cells
        .iter()
        .filter_map(|cell| Some((cell.name.as_str(), cell.changed.as_deref()?)))
        .unzip();
    if names.is_empty() {
        return Err(GridEditError::InvalidValue);
    }
    Ok(format!(
        "INSERT INTO {table} ({}) VALUES ({}) IF NOT EXISTS",
        names.join(", "),
        values.join(", ")
    ))
}

fn deleted(table: &str, cells: &[Cell<'_>]) -> Result<String, GridEditError> {
    let unchanged = cells
        .iter()
        .filter(|cell| !cell.column.key && !cell.column.generated)
        .map(compared)
        .collect::<Result<Vec<_>, _>>()?;
    let condition = if unchanged.is_empty() {
        "EXISTS".into()
    } else {
        unchanged.join(" AND ")
    };
    Ok(format!(
        "DELETE FROM {table} WHERE {} IF {condition}",
        key(cells)?
    ))
}

fn updated(table: &str, cells: &[Cell<'_>]) -> Result<Option<String>, GridEditError> {
    let mut changes = Vec::new();
    let mut unchanged = Vec::new();
    for cell in cells {
        if let Some(value) = &cell.changed {
            changes.push(format!("{} = {value}", cell.name));
            unchanged.push(compared(cell)?);
        }
    }
    if changes.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "UPDATE {table} SET {} WHERE {} IF {}",
        changes.join(", "),
        key(cells)?,
        unchanged.join(" AND ")
    )))
}

fn duration(text: &str) -> bool {
    let mut rest = text.strip_prefix('-').unwrap_or(text);
    let mut parts = 0;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (number, after) = rest.split_at(digits);
        let unit = UNITS
            .iter()
            .chain(&["s"])
            .find_map(|unit| after.strip_prefix(unit));
        let (Ok(_), Some(after)) = (number.parse::<i64>(), unit) else {
            return false;
        };
        rest = after;
        parts += 1;
    }
    parts > 0
}

fn shaped(text: &str, pattern: &str) -> bool {
    text.len() == pattern.len()
        && text
            .bytes()
            .zip(pattern.bytes())
            .all(|(byte, expected)| match expected {
                b'0' => byte.is_ascii_digit(),
                b'x' => byte.is_ascii_hexdigit(),
                expected => byte == expected,
            })
}

fn time(text: &str) -> bool {
    let (clock, fraction) = text.split_once('.').unwrap_or((text, "0"));
    shaped(clock, "00:00:00")
        && (1..=9).contains(&fraction.len())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn timestamp(text: &str) -> bool {
    let Some((date, rest)) = text.split_at_checked(10) else {
        return false;
    };
    let clock = rest.strip_prefix([' ', 'T']).map(|clock| {
        let zone = clock.find(['+', '-', 'Z']).unwrap_or(clock.len());
        let (clock, zone) = clock.split_at(zone);
        let known = ["", "Z", "+0000", "+00:00"].contains(&zone)
            || zone
                .strip_prefix(['+', '-'])
                .is_some_and(|zone| shaped(zone, "0000") || shaped(zone, "00:00"));
        known && (shaped(clock, "00:00") || time(clock))
    });
    shaped(date, "0000-00-00") && clock.unwrap_or(rest.is_empty())
}

fn blob(text: &str) -> Option<Vec<u8>> {
    let digits = text.strip_prefix("0x").or(text.strip_prefix("0X"))?;
    if digits.len() % 2 != 0 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok())
        .collect()
}

fn whole(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn bounded(text: &str, name: &str, low: i64, high: i64) -> Result<Value, String> {
    text.parse()
        .ok()
        .filter(|number| (low..=high).contains(number))
        .map(Value::Integer)
        .ok_or_else(|| format!("Enter a {name} from {low} to {high}."))
}

fn utc(text: &str) -> String {
    let clock = text.get(10..).unwrap_or_default();
    if clock.contains(['+', '-', 'Z']) {
        text.into()
    } else {
        format!("{text}+0000")
    }
}

impl EditLanguage for Cql {
    fn edit(
        &self,
        target: &[String],
        columns: &[GridEditColumn],
        row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError> {
        let table = quoted_path(target)?;
        let cells = cells(columns, row)?;
        if row.inserted {
            inserted(&table, &cells).map(Some)
        } else if row.deleted {
            deleted(&table, &cells).map(Some)
        } else {
            updated(&table, &cells)
        }
    }

    fn parse_value(&self, database_type: &str, text: &str) -> Result<Value, String> {
        let trimmed = text.trim();
        let checked = |valid: bool, value: fn(String) -> Value, message: &str| {
            valid
                .then(|| value(trimmed.to_owned()))
                .ok_or_else(|| message.to_owned())
        };
        match database_type {
            "text" | "varchar" | "ascii" => Ok(Value::Text(text.into())),
            "tinyint" => bounded(trimmed, "whole number", -128, 127),
            "smallint" => bounded(trimmed, "whole number", -32_768, 32_767),
            "int" => bounded(trimmed, "whole number", i32::MIN.into(), i32::MAX.into()),
            "bigint" => bounded(trimmed, "whole number", i64::MIN, i64::MAX),
            "varint" => checked(whole(trimmed), Value::Decimal, WHOLE),
            "decimal" => parse_grid_edit_value_checked("numeric", text),
            "float" => parse_grid_edit_value_checked("real", text),
            "double" => parse_grid_edit_value_checked("double precision", text),
            "boolean" => parse_grid_edit_value_checked("boolean", text),
            "blob" => blob(trimmed).map(Value::Binary).ok_or_else(|| BLOB.into()),
            "uuid" | "timeuuid" => checked(
                shaped(trimmed, "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"),
                Value::Uuid,
                UUID,
            ),
            "inet" => checked(
                trimmed.parse::<std::net::IpAddr>().is_ok(),
                Value::Text,
                INET,
            ),
            "duration" => checked(duration(trimmed), Value::Text, DURATION),
            "date" => checked(shaped(trimmed, "0000-00-00"), Value::Date, DATE),
            "time" => checked(time(trimmed), Value::Time, TIME),
            "timestamp" if timestamp(trimmed) => Ok(Value::Timestamp(utc(trimmed))),
            "timestamp" => Err(TIMESTAMP.into()),
            _ => checked(
                serde_json::from_str::<serde_json::Value>(trimmed)
                    .is_ok_and(|value| value.is_object() || value.is_array()),
                Value::Json,
                JSON,
            ),
        }
    }

    fn date_time(&self, database_type: &str) -> Option<GridTemporalKind> {
        match database_type {
            "date" => Some(GridTemporalKind::Date),
            "time" => Some(GridTemporalKind::Time),
            "timestamp" => Some(GridTemporalKind::Timestamp),
            _ => None,
        }
    }

    fn text_type(&self, database_type: &str) -> bool {
        matches!(database_type, "text" | "varchar" | "ascii")
    }

    fn action(
        &self,
        action: NosqlAction<'_>,
        view: bool,
        target: &[String],
    ) -> Result<String, &'static str> {
        let table = quoted_path(target).map_err(|_| "The table name is not valid.")?;
        match action {
            NosqlAction::Drop if view => Ok(format!("DROP MATERIALIZED VIEW {table};")),
            NosqlAction::Drop => Ok(format!("DROP TABLE {table};")),
            NosqlAction::Empty if view => {
                Err("A materialized view cannot be emptied. Empty its table.")
            }
            NosqlAction::Empty => Ok(format!("TRUNCATE TABLE {table};")),
            NosqlAction::Rename(_) => Err("The server cannot rename a table."),
            NosqlAction::Read { limit: Some(limit) } => {
                Ok(format!("SELECT * FROM {table} LIMIT {limit};"))
            }
            NosqlAction::Read { limit: None } => Ok(format!("SELECT * FROM {table};")),
        }
    }
}
