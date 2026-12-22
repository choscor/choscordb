use crate::structure_edit::{expression, hides_more_sql, invalid_type};

const MAX_TYPE_BYTES: usize = 1024;
const NEVER_NULL: [&str; 6] = [
    "Array",
    "Map",
    "Nested",
    "Variant",
    "Dynamic",
    "AggregateFunction",
];

fn wrapped<'a>(data_type: &'a str, wrapper: &str) -> Option<&'a str> {
    let (head, rest) = data_type.trim().split_at_checked(wrapper.len())?;
    if !head.eq_ignore_ascii_case(wrapper) {
        return None;
    }
    rest.trim_start()
        .strip_prefix('(')?
        .strip_suffix(')')
        .map(str::trim)
}

pub fn value_type(database_type: &str) -> &str {
    let mut value = database_type.trim();
    while let Some(inner) = wrapped(value, "Nullable").or_else(|| wrapped(value, "LowCardinality"))
    {
        value = inner;
    }
    value
}

pub(crate) fn integer_fits(database_type: &str, text: &str) -> bool {
    let kind = value_type(database_type).to_ascii_lowercase();
    let (signed, bits) = match (kind.strip_prefix("uint"), kind.strip_prefix("int")) {
        (Some(bits), _) => (false, bits),
        (None, Some(bits)) => (true, bits),
        (None, None) => return true,
    };
    let Some(bits) = bits
        .parse::<u32>()
        .ok()
        .filter(|bits| (8..=128).contains(bits))
    else {
        return true;
    };
    let text = text.trim();
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }
    if signed {
        text.parse::<i128>()
            .is_ok_and(|value| value >> (bits - 1) == if value < 0 { -1 } else { 0 })
    } else {
        text.parse::<u128>()
            .is_ok_and(|value| bits == 128 || value >> bits == 0)
            || digits.bytes().all(|digit| digit == b'0')
    }
}

pub fn interval(database_type: &str) -> bool {
    let value = value_type(database_type).to_ascii_lowercase();
    value
        .strip_prefix("interval")
        .is_some_and(|unit| unit.starts_with(|first: char| first.is_ascii_alphabetic()))
}

pub fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

pub(crate) fn data_type(text: &str) -> Result<String, String> {
    let mut quoted = false;
    let known = text.chars().all(|c| {
        if c == '\'' {
            quoted = !quoted;
            return true;
        }
        quoted
            || c.is_ascii_alphanumeric()
            || matches!(c, ' ' | '_' | '(' | ')' | ',' | '.' | '=' | '-' | '+')
    });
    if text.len() > MAX_TYPE_BYTES || !known || hides_more_sql(text) || expression(text).is_err() {
        return Err(invalid_type(text));
    }
    Ok(text.to_owned())
}

pub(crate) fn allows_null(data_type: &str) -> bool {
    match wrapped(data_type, "LowCardinality") {
        Some(inner) => allows_null(inner),
        None => wrapped(data_type, "Nullable").is_some(),
    }
}

pub(crate) fn nullable_type(data_type: &str) -> Result<String, String> {
    if allows_null(data_type) {
        return Ok(data_type.to_owned());
    }
    if let Some(inner) = wrapped(data_type, "LowCardinality") {
        return Ok(format!("LowCardinality({})", nullable_type(inner)?));
    }
    let head = data_type.split('(').next().unwrap_or_default().trim();
    if NEVER_NULL
        .iter()
        .any(|never| never.eq_ignore_ascii_case(head))
    {
        return Err(format!(
            "ClickHouse cannot store NULL in the type {head}. Require a value for the column."
        ));
    }
    Ok(format!("Nullable({data_type})"))
}

pub(crate) fn required_type(data_type: &str) -> String {
    match (
        wrapped(data_type, "LowCardinality"),
        wrapped(data_type, "Nullable"),
    ) {
        (Some(inner), _) => format!("LowCardinality({})", required_type(inner)),
        (None, Some(inner)) => inner.to_owned(),
        (None, None) => data_type.to_owned(),
    }
}

pub(crate) fn column_type(data_type: &str, nullable: bool) -> Result<String, String> {
    if nullable {
        nullable_type(data_type)
    } else if allows_null(data_type) {
        Err(format!(
            "The type {data_type} allows NULL. Remove Nullable from the type or allow NULL."
        ))
    } else {
        Ok(data_type.to_owned())
    }
}

pub(crate) fn table_engine(primary_key: Option<&str>) -> String {
    let order = primary_key.map_or_else(|| "tuple()".to_owned(), |columns| format!("({columns})"));
    format!("\nENGINE = MergeTree\nORDER BY {order}")
}
