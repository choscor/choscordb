use crate::{
    RowLimit, SqlDialect, TemplateKind,
    format::{Kind, Token, lex},
    nosql_edit::{EditLanguage, NosqlAction},
    reads_only::code_tokens,
    templates::object_path,
};
use choscordb_driver_api::{
    GridCellExpression, GridEditColumn, GridEditError, GridEditRow, GridTemporalKind, Value,
    parse_grid_edit_value_checked,
};
use serde_json::Value as Json;

pub(crate) const ORDINARY_STARTS: [&str; 6] =
    ["SELECT", "INSERT", "UPDATE", "DELETE", "EXISTS", "CREATE"];
const MAP: &str = "Enter a JSON object, for example {\"name\": \"value\"}.";
const LIST: &str = "Enter a JSON array, for example [1, 2].";
const TEXT_SET: &str = "Enter a JSON array of different texts, for example [\"a\", \"b\"].";
const NUMBER_SET: &str = "Enter a JSON array of different numbers, for example [1, 2].";

pub(crate) struct PartiQl;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartiQlStatement {
    CreateTable(String),
    DropTable(String),
    Run { text: String, limit: Option<u64> },
}

fn name(token: &Token<'_>) -> Option<String> {
    let inner = token
        .text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'));
    match (inner, token.kind) {
        (Some(inner), _) => Some(inner.replace("\"\"", "\"")),
        (None, Kind::Word) => Some(token.text.to_owned()),
        _ => None,
    }
}

fn is(token: &Token<'_>, word: &str) -> bool {
    token.text.eq_ignore_ascii_case(word)
}

fn definition(text: &str) -> Option<&str> {
    let (statement, definition) = text.split_at_checked(text.find('{')?)?;
    let mut words = statement.split_whitespace();
    let create = words.next()?.eq_ignore_ascii_case("CREATE")
        && words.next()?.eq_ignore_ascii_case("TABLE")
        && words.next().is_none();
    create.then_some(definition)
}

pub fn parse_partiql(statement: &str) -> PartiQlStatement {
    let text = statement.trim();
    let text = text.strip_suffix(';').unwrap_or(text).trim_end();
    let run = |text: &str, limit| PartiQlStatement::Run {
        text: text.to_owned(),
        limit,
    };
    if let Some(definition) = definition(text) {
        return PartiQlStatement::CreateTable(definition.to_owned());
    }
    let Ok(tokens) = lex(text, SqlDialect::PartiQl) else {
        return run(text, None);
    };
    let code = code_tokens(&tokens);
    if let [drop, table, target] = code.as_slice()
        && is(drop, "DROP")
        && is(table, "TABLE")
        && let Some(name) = name(target)
    {
        return PartiQlStatement::DropTable(name);
    }
    if let [first, .., limit, count] = code.as_slice()
        && is(first, "SELECT")
        && is(limit, "LIMIT")
        && let Ok(count) = count.text.parse()
        && let Some(rest) = text.get(..limit.start)
    {
        return run(rest.trim_end(), Some(count));
    }
    run(text, None)
}

pub fn partiql_whole_table(statement: &str) -> Option<String> {
    let PartiQlStatement::Run { text, .. } = parse_partiql(statement) else {
        return None;
    };
    let tokens = lex(&text, SqlDialect::PartiQl).ok()?;
    match code_tokens(&tokens).as_slice() {
        [select, star, from, table, rest @ ..]
            if is(select, "SELECT") && star.text == "*" && is(from, "FROM") =>
        {
            let plain = rest.first().is_none_or(|next| is(next, "WHERE"));
            plain.then(|| name(table)).flatten()
        }
        _ => None,
    }
}

pub(crate) fn limited(statement: &str, limit: u32) -> RowLimit {
    let unchanged = RowLimit {
        sql: statement.to_owned(),
        applied: None,
    };
    let PartiQlStatement::Run { text, limit: own } = parse_partiql(statement) else {
        return unchanged;
    };
    let selects = text
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("SELECT"));
    if !selects || own.is_some_and(|own| own <= u64::from(limit)) {
        return unchanged;
    }
    RowLimit {
        sql: format!("{text}\nLIMIT {limit}"),
        applied: Some(limit),
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn nested(value: &Json) -> String {
    match value {
        Json::Null => "NULL".into(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => number.to_string(),
        Json::String(value) => text(value),
        Json::Array(items) => {
            let items: Vec<_> = items.iter().map(nested).collect();
            format!("[{}]", items.join(", "))
        }
        Json::Object(fields) => {
            let fields: Vec<_> = fields
                .iter()
                .map(|(name, value)| format!("{}: {}", text(name), nested(value)))
                .collect();
            format!("{{{}}}", fields.join(", "))
        }
    }
}

fn value(kind: &str, value: &Value) -> Result<String, GridEditError> {
    match value {
        Value::Null => Ok("NULL".into()),
        Value::Bool(flag) => Ok(flag.to_string()),
        Value::Integer(number) => Ok(number.to_string()),
        Value::Decimal(number) => Ok(number.clone()),
        Value::Text(value) => Ok(text(value)),
        Value::Json(written) => {
            let found: Json =
                serde_json::from_str(written).map_err(|_| GridEditError::InvalidValue)?;
            match (kind.ends_with(" set"), &found) {
                (true, Json::Array(items)) => {
                    let items: Vec<_> = items.iter().map(nested).collect();
                    Ok(format!("<<{}>>", items.join(", ")))
                }
                _ => Ok(nested(&found)),
            }
        }
        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
            Err(GridEditError::DeferredParameter)
        }
        _ => Err(GridEditError::OpaqueParameter),
    }
}

fn filter(columns: &[GridEditColumn], row: &GridEditRow) -> Result<String, GridEditError> {
    let mut keyed = false;
    let mut found = Vec::new();
    for (column, original) in columns.iter().zip(&row.original) {
        if column.name.is_empty() || (column.generated && !column.key) {
            continue;
        }
        let name = quoted(&column.name);
        if *original == Value::Null {
            if column.key {
                return Err(GridEditError::UnsafeOriginal);
            }
            found.push(format!("({name} IS MISSING OR {name} IS NULL)"));
            continue;
        }
        match value(&column.database_type, original) {
            Ok(value) => found.push(format!("{name} = {value}")),
            Err(GridEditError::OpaqueParameter) if !column.key && !row.deleted => continue,
            Err(GridEditError::OpaqueParameter) => return Err(GridEditError::OpaqueMatch),
            Err(_) => return Err(GridEditError::UnsafeOriginal),
        }
        keyed |= column.key;
    }
    if keyed {
        Ok(found.join(" AND "))
    } else {
        Err(GridEditError::OpaqueMatch)
    }
}

type Cell<'a> = (&'a GridEditColumn, Option<String>);

fn touched<'a>(
    columns: &'a [GridEditColumn],
    row: &GridEditRow,
) -> Result<Vec<Cell<'a>>, GridEditError> {
    columns
        .iter()
        .zip(&row.current)
        .zip(&row.touched)
        .enumerate()
        .filter(|(_, (_, touched))| **touched)
        .map(|(index, ((column, current), _))| {
            let written = match row.expressions.get(index).copied().flatten() {
                Some(GridCellExpression::Default) => None,
                Some(_) => return Err(GridEditError::InvalidValue),
                None => Some(value(&column.database_type, current)?),
            };
            Ok((column, written))
        })
        .collect()
}

impl EditLanguage for PartiQl {
    fn edit(
        &self,
        target: &[String],
        columns: &[GridEditColumn],
        row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError> {
        let table = quoted(target.last().ok_or(GridEditError::InvalidIdentifier)?);
        if row.inserted {
            let fields: Vec<_> = touched(columns, row)?
                .into_iter()
                .filter_map(|(column, value)| Some(format!("{}: {}", text(&column.name), value?)))
                .collect();
            return Ok(Some(format!(
                "INSERT INTO {table} VALUE {{{}}}",
                fields.join(", ")
            )));
        }
        if row.deleted {
            let filter = filter(columns, row)?;
            return Ok(Some(format!(
                "DELETE FROM {table} WHERE {filter} RETURNING ALL OLD *"
            )));
        }
        let mut changes = Vec::new();
        for (column, value) in touched(columns, row)? {
            if column.key {
                return Err(GridEditError::ColumnNotEditable);
            }
            let name = quoted(&column.name);
            changes.push(match value {
                Some(value) => format!("SET {name} = {value}"),
                None => format!("REMOVE {name}"),
            });
        }
        if changes.is_empty() {
            return Ok(None);
        }
        Ok(Some(format!(
            "UPDATE {table} {} WHERE {} RETURNING ALL NEW *",
            changes.join(" "),
            filter(columns, row)?
        )))
    }

    fn parse_value(&self, database_type: &str, written: &str) -> Result<Value, String> {
        let shaped = |valid: fn(&Json) -> bool, message: &str| {
            serde_json::from_str::<Json>(written)
                .ok()
                .filter(valid)
                .map(|_| Value::Json(written.into()))
                .ok_or_else(|| message.to_owned())
        };
        let items = |found: &Json, valid: fn(&Json) -> bool| {
            found.as_array().is_some_and(|items| {
                let different = items
                    .iter()
                    .enumerate()
                    .all(|(index, item)| items.iter().skip(index + 1).all(|other| other != item));
                !items.is_empty() && different && items.iter().all(valid)
            })
        };
        match database_type {
            "number" => parse_grid_edit_value_checked("decimal", written),
            "boolean" => parse_grid_edit_value_checked("bool", written),
            "map" => shaped(Json::is_object, MAP),
            "list" => shaped(Json::is_array, LIST),
            "string set" | "number set" => {
                let (valid, message): (fn(&Json) -> bool, _) = if database_type == "string set" {
                    (Json::is_string, TEXT_SET)
                } else {
                    (Json::is_number, NUMBER_SET)
                };
                serde_json::from_str::<Json>(written)
                    .ok()
                    .filter(|found| items(found, valid))
                    .map(|_| Value::Json(written.into()))
                    .ok_or_else(|| message.to_owned())
            }
            _ => Ok(Value::Text(written.into())),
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
        _view: bool,
        target: &[String],
    ) -> Result<String, &'static str> {
        let table = quoted(target.last().ok_or("The table name is not valid.")?);
        match action {
            NosqlAction::Drop => Ok(format!("DROP TABLE {table};")),
            NosqlAction::Empty => {
                Err("DynamoDB cannot empty a table. Drop the table and create it again.")
            }
            NosqlAction::Rename(_) => Err("DynamoDB cannot rename a table."),
            NosqlAction::Read { limit: Some(limit) } => {
                Ok(format!("SELECT * FROM {table} LIMIT {limit};"))
            }
            NosqlAction::Read { limit: None } => Ok(format!("SELECT * FROM {table};")),
        }
    }
}

pub(crate) fn template(
    kind: TemplateKind,
    qualified_name: &str,
    columns: &[&str],
) -> Result<String, String> {
    let path = object_path(qualified_name).map_err(|error| error.to_string())?;
    let table = quoted(path.last().map_or("", String::as_str));
    let named: Vec<_> = if columns.is_empty() {
        vec!["key"]
    } else {
        columns.to_vec()
    };
    Ok(match kind {
        TemplateKind::Select => format!("SELECT * FROM {table} LIMIT 100;"),
        TemplateKind::Insert => {
            let fields: Vec<_> = named
                .iter()
                .map(|name| format!("{}: ''", text(name)))
                .collect();
            format!("INSERT INTO {table} VALUE {{{}}};", fields.join(", "))
        }
        TemplateKind::Update => format!("UPDATE {table} SET \"field\" = '' WHERE \"key\" = '';"),
        TemplateKind::Delete => format!("DELETE FROM {table} WHERE \"key\" = '';"),
    })
}
