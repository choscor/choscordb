use super::language::MongoShell;
use super::write::{document, mongo_collection, mongo_text, mongo_value, real};
use crate::nosql_edit::{EditLanguage, NosqlAction};
use base64::{Engine, engine::general_purpose::STANDARD};
use choscordb_driver_api::{
    GridCellExpression, GridEditColumn, GridEditError, GridEditRow, GridTemporalKind,
    MAX_GRID_BINARY_BYTES, Value, parse_grid_edit_value_checked,
};

const OBJECT_ID: &str = "Enter 24 hexadecimal digits.";
const UUID: &str = "Enter a UUID, for example 123e4567-e89b-12d3-a456-426614174000.";
const DATE: &str = "Enter a date, for example 2024-01-31 or 2024-01-31 15:30:00.";
const OBJECT: &str = "Enter a JSON object, for example {\"name\": \"value\"}.";
const ARRAY: &str = "Enter a JSON array, for example [1, 2].";
const INT: &str = "Enter a whole number from -2147483648 to 2147483647.";

fn hexadecimal(text: &str, digits: usize) -> bool {
    text.len() == digits && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn date(text: &str) -> bool {
    let day = text.get(..10).unwrap_or_default().as_bytes();
    let rest = text.get(10..).unwrap_or_default();
    let digits = |byte: &u8, index: usize| match index {
        4 | 7 => *byte == b'-',
        _ => byte.is_ascii_digit(),
    };
    day.len() == 10
        && day
            .iter()
            .enumerate()
            .all(|(index, byte)| digits(byte, index))
        && (rest.is_empty() || (rest.starts_with(['T', ' ']) && rest.len() >= 9))
}

fn call(name: &str, text: &str) -> String {
    format!("{name}({})", mongo_text(text.trim()))
}

fn whole(kind: &str, number: i64) -> String {
    match kind {
        "long" => call("NumberLong", &number.to_string()),
        _ => number.to_string(),
    }
}

fn written(kind: &str, text: &str) -> Result<String, GridEditError> {
    Ok(match kind {
        "objectId" => call("ObjectId", text),
        "date" => call("ISODate", text),
        "uuid" => call("UUID", text),
        "decimal" => call("NumberDecimal", text),
        "object" | "array" => {
            mongo_value(&serde_json::from_str(text).map_err(|_| GridEditError::InvalidValue)?)
        }
        _ => mongo_text(text),
    })
}

fn value(kind: &str, value: &Value) -> Result<String, GridEditError> {
    match value {
        Value::Null => Ok("null".into()),
        Value::Bool(flag) => Ok(flag.to_string()),
        Value::Integer(number) => Ok(whole(kind, *number)),
        Value::Real(number) => Ok(real(*number)),
        Value::Decimal(text) => Ok(call("NumberDecimal", text)),
        Value::Json(text) => written("object", text),
        Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text) => written(kind, text),
        Value::Binary(bytes) if bytes.len() > MAX_GRID_BINARY_BYTES => {
            Err(GridEditError::BinaryReviewLimit)
        }
        Value::Binary(bytes) => Ok(format!(
            "BinData(0, {})",
            mongo_text(&STANDARD.encode(bytes))
        )),
        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
            Err(GridEditError::DeferredParameter)
        }
        Value::FallbackText { .. } | Value::Unavailable { .. } => {
            Err(GridEditError::OpaqueParameter)
        }
    }
}

fn path_like(name: &str) -> bool {
    name.starts_with('$') || name.contains('.')
}

fn cell(kind: &str, current: &Value, expression: Option<GridCellExpression>) -> Written {
    match expression {
        Some(GridCellExpression::Default) => Ok(None),
        Some(_) => Ok(Some("ISODate()".into())),
        None => value(kind, current).map(Some),
    }
}

type Written = Result<Option<String>, GridEditError>;
type Cells<'a> = Vec<(&'a str, Option<String>)>;

fn touched<'a>(
    columns: &'a [GridEditColumn],
    row: &GridEditRow,
) -> Result<Cells<'a>, GridEditError> {
    let cells = columns.iter().zip(&row.current).zip(&row.touched);
    cells
        .enumerate()
        .filter(|(_, (_, touched))| **touched)
        .map(|(index, ((column, current), _))| {
            let expression = row.expressions.get(index).copied().flatten();
            let text = cell(&column.database_type, current, expression)?;
            Ok((column.name.as_str(), text))
        })
        .collect()
}

fn filter(columns: &[GridEditColumn], row: &GridEditRow) -> Result<String, GridEditError> {
    let mut fields = Vec::new();
    let mut keyed = false;
    for (column, original) in columns.iter().zip(&row.original) {
        let compared = column.key || (!column.generated && !path_like(&column.name));
        if column.name.is_empty() || !compared {
            continue;
        }
        match value(&column.database_type, original) {
            Ok(text) => fields.push((column.name.as_str(), text)),
            Err(GridEditError::OpaqueParameter) if !column.key && !row.deleted => continue,
            Err(GridEditError::OpaqueParameter) => return Err(GridEditError::OpaqueMatch),
            Err(_) => return Err(GridEditError::UnsafeOriginal),
        }
        keyed |= column.key;
    }
    if keyed {
        Ok(document(fields))
    } else {
        Err(GridEditError::OpaqueMatch)
    }
}

fn changes(cells: Cells<'_>) -> Result<Option<String>, GridEditError> {
    if cells.iter().any(|(name, _)| path_like(name)) {
        return Err(GridEditError::ColumnNotEditable);
    }
    let (set, unset): (Vec<_>, Vec<_>) = cells.into_iter().partition(|(_, text)| text.is_some());
    let set: Vec<_> = set
        .into_iter()
        .filter_map(|(name, text)| Some((name, text?)))
        .collect();
    let mut operators = Vec::new();
    if !set.is_empty() {
        operators.push(("$set", document(set)));
    }
    if !unset.is_empty() {
        let unset = unset.into_iter().map(|(name, _)| (name, "\"\"".into()));
        operators.push(("$unset", document(unset)));
    }
    Ok((!operators.is_empty()).then(|| document(operators)))
}

impl EditLanguage for MongoShell {
    fn edit(
        &self,
        target: &[String],
        columns: &[GridEditColumn],
        row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError> {
        let collection = mongo_collection(target);
        if row.inserted {
            let fields = touched(columns, row)?
                .into_iter()
                .filter_map(|(name, text)| Some((name, text?)));
            return Ok(Some(format!(
                "{collection}.insertOne({})",
                document(fields)
            )));
        }
        let filter = filter(columns, row)?;
        if row.deleted {
            return Ok(Some(format!("{collection}.deleteOne({filter})")));
        }
        Ok(changes(touched(columns, row)?)?
            .map(|changes| format!("{collection}.updateOne({filter}, {changes})")))
    }

    fn parse_value(&self, database_type: &str, text: &str) -> Result<Value, String> {
        let trimmed = text.trim();
        let checked = |valid: bool, value: Value, message: &str| {
            valid.then_some(value).ok_or_else(|| message.to_owned())
        };
        let json = || serde_json::from_str::<serde_json::Value>(text).ok();
        match database_type {
            "int" => match trimmed.parse::<i32>() {
                Ok(number) => Ok(Value::Integer(number.into())),
                Err(_) => Err(INT.into()),
            },
            "long" => parse_grid_edit_value_checked("bigint", text),
            "double" => parse_grid_edit_value_checked("real", text),
            "bool" | "decimal" => parse_grid_edit_value_checked(database_type, text),
            "objectId" => checked(
                hexadecimal(trimmed, 24),
                Value::Text(trimmed.into()),
                OBJECT_ID,
            ),
            "uuid" => checked(
                hexadecimal(&trimmed.replace('-', ""), 32),
                Value::Uuid(trimmed.into()),
                UUID,
            ),
            "date" => checked(date(trimmed), Value::Timestamp(trimmed.into()), DATE),
            "object" => checked(
                json().is_some_and(|json| json.is_object()),
                Value::Json(text.into()),
                OBJECT,
            ),
            "array" => checked(
                json().is_some_and(|json| json.is_array()),
                Value::Json(text.into()),
                ARRAY,
            ),
            _ => Ok(Value::Text(text.into())),
        }
    }

    fn date_time(&self, database_type: &str) -> Option<GridTemporalKind> {
        (database_type == "date").then_some(GridTemporalKind::Timestamp)
    }

    fn action(
        &self,
        action: NosqlAction<'_>,
        view: bool,
        target: &[String],
    ) -> Result<String, &'static str> {
        let collection = mongo_collection(target);
        Ok(match action {
            NosqlAction::Drop => format!("{collection}.drop();"),
            NosqlAction::Empty if view => return Err("Only collections support this action."),
            NosqlAction::Empty => format!("{collection}.deleteMany({{}});"),
            NosqlAction::Rename(_) if view => {
                return Err("MongoDB does not support renaming views.");
            }
            NosqlAction::Rename(name) => {
                format!("{collection}.renameCollection({});", mongo_text(name))
            }
            NosqlAction::Read { limit: Some(limit) } => {
                format!("{collection}.find().limit({limit});")
            }
            NosqlAction::Read { limit: None } => format!("{collection}.find();"),
        })
    }
    fn text_type(&self, database_type: &str) -> bool {
        matches!(database_type, "string" | "null" | "")
    }
}
