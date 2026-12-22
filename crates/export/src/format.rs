use choscordb_driver_api::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqlDialect {
    Sqlite,
    Postgres,
    Mysql,
    Oracle,
    SqlServer,
    Duckdb,
    ClickHouse,
}

impl From<GridEditDriver> for SqlDialect {
    fn from(driver: GridEditDriver) -> Self {
        match driver {
            GridEditDriver::Sqlite => Self::Sqlite,
            GridEditDriver::Postgres => Self::Postgres,
            GridEditDriver::Mysql => Self::Mysql,
            GridEditDriver::Oracle => Self::Oracle,
            GridEditDriver::SqlServer => Self::SqlServer,
            GridEditDriver::Duckdb => Self::Duckdb,
            GridEditDriver::ClickHouse => Self::ClickHouse,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineBreak {
    #[default]
    Crlf,
    Lf,
}
impl LineBreak {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Crlf => "\r\n",
            Self::Lf => "\n",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvOptions {
    pub delimiter: char,
    pub quote: char,
    pub line_break: LineBreak,
    pub null_text: String,
    pub header: bool,
}
impl Default for CsvOptions {
    fn default() -> Self {
        Self {
            delimiter: ',',
            quote: '"',
            line_break: LineBreak::Crlf,
            null_text: String::new(),
            header: true,
        }
    }
}
impl CsvOptions {
    pub fn validate(&self) -> Result<()> {
        let line_break = |c: char| c == '\r' || c == '\n';
        if self.delimiter == self.quote {
            return Err(invalid("The delimiter and the quote must be different."));
        }
        if line_break(self.delimiter) || line_break(self.quote) {
            return Err(invalid(
                "The delimiter and the quote cannot be line breaks.",
            ));
        }
        if self
            .null_text
            .contains(|c: char| c == self.delimiter || c == self.quote || line_break(c))
        {
            return Err(invalid(
                "The NULL text cannot contain the delimiter, the quote or a line break.",
            ));
        }
        Ok(())
    }
    pub(crate) fn escape(&self, value: &str) -> String {
        value.replace(self.quote, &format!("{0}{0}", self.quote))
    }
    pub fn field(&self, value: &str) -> String {
        format!("{0}{1}{0}", self.quote, self.escape(value))
    }
    pub(crate) fn value(&self, value: &Value) -> Result<String> {
        if matches!(value, Value::Null) {
            Ok(self.null_text.clone())
        } else {
            plain(value).map(|text| self.field(&text))
        }
    }
}
#[derive(Clone, Debug)]
pub enum ExportFormat {
    Csv(CsvOptions),
    Json,
    JsonLines,
    SqlInsert {
        table: Vec<String>,
        dialect: SqlDialect,
    },
    Xlsx,
}
fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}
pub(crate) fn unavailable(database_type: &str, reason: &str) -> DriverError {
    invalid(&format!(
        "Cannot export unavailable {database_type} value: {reason}"
    ))
}
pub(crate) fn unsafe_fallback() -> DriverError {
    invalid("Cannot export a fallback value as a SQL literal")
}
pub(crate) fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 15) as usize] as char);
    }
    s
}
fn quoted(value: &str) -> String {
    serde_json::to_string(value).expect("string serialization is infallible")
}
pub fn valid_decimal(value: &str) -> bool {
    let b = value.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'-'));
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            i += 1;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if start == i {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if start == i {
            return false;
        }
    }
    i == b.len()
}
pub(crate) fn plain(value: &Value) -> Result<String> {
    Ok(match value {
        Value::Null => String::new(),
        Value::Bool(v) => v.to_string(),
        Value::Integer(v) => v.to_string(),
        Value::Real(v) => real_text(*v),
        Value::Decimal(v)
        | Value::Text(v)
        | Value::Date(v)
        | Value::Time(v)
        | Value::Timestamp(v)
        | Value::Uuid(v)
        | Value::Json(v) => v.clone(),
        Value::Binary(v) => format!("\\x{}", hex(v)),
        Value::Deferred { .. } => return Err(invalid("Deferred value was not resolved")),
        Value::FallbackText { text, .. } => text.clone(),
        Value::DeferredFallback { .. } => {
            return Err(invalid("Deferred fallback was not resolved"));
        }
        Value::Unavailable {
            database_type,
            reason,
        } => return Err(unavailable(database_type, reason)),
    })
}
pub(crate) fn json(value: &Value) -> Result<String> {
    Ok(match value {
        Value::Null => "null".into(),
        Value::Bool(v) => v.to_string(),
        Value::Integer(v) => v.to_string(),
        Value::Real(v) if v.is_finite() => {
            serde_json::to_string(v).map_err(|_| invalid("Invalid floating value"))?
        }
        Value::Real(v) => format!("{{\"float\":{}}}", quoted(&real_text(*v))),
        Value::Decimal(v) => format!("{{\"decimal\":{}}}", quoted(v)),
        Value::Binary(v) => format!("{{\"binary_hex\":{}}}", quoted(&hex(v))),
        Value::Json(v) => format!("{{\"json\":{}}}", quoted(v)),
        Value::FallbackText {
            text,
            database_type,
        } => format!(
            "{{\"fallback_text\":{},\"database_type\":{}}}",
            quoted(text),
            quoted(database_type)
        ),
        Value::Unavailable {
            database_type,
            reason,
        } => return Err(unavailable(database_type, reason)),
        Value::DeferredFallback { .. } => {
            return Err(invalid("Deferred fallback was not resolved"));
        }
        Value::Deferred { .. } => return Err(invalid("Deferred value was not resolved")),
        _ => quoted(&plain(value)?),
    })
}
pub(crate) fn identifier(value: &str, dialect: SqlDialect) -> Result<String> {
    if value.is_empty() || value.contains('\0') {
        return Err(invalid("Invalid SQL identifier"));
    }
    let quote = if matches!(dialect, SqlDialect::Mysql) {
        '`'
    } else {
        '"'
    };
    let doubled = value.replace(quote, &format!("{quote}{quote}"));
    let escaped = if dialect == SqlDialect::ClickHouse {
        doubled.replace('\\', "\\\\")
    } else {
        doubled
    };
    Ok(format!("{quote}{escaped}{quote}"))
}
fn real_literal(value: f64, dialect: SqlDialect) -> Result<String> {
    let text = real_text(value);
    let special = !value.is_finite() || (value == 0.0 && value.is_sign_negative());
    Ok(match dialect {
        SqlDialect::Postgres if special => format!("'{text}'::float8"),
        SqlDialect::Duckdb if special => format!("'{text}'::DOUBLE"),
        SqlDialect::ClickHouse if special => format!("toFloat64('{text}')"),
        SqlDialect::Oracle if value.is_nan() => "BINARY_DOUBLE_NAN".into(),
        SqlDialect::Oracle if value == f64::INFINITY => "BINARY_DOUBLE_INFINITY".into(),
        SqlDialect::Oracle if value == f64::NEG_INFINITY => "-BINARY_DOUBLE_INFINITY".into(),
        SqlDialect::Oracle => format!("{text}d"),
        SqlDialect::Sqlite if value == f64::INFINITY => "9e999".into(),
        SqlDialect::Sqlite if value == f64::NEG_INFINITY => "-9e999".into(),
        _ if !value.is_finite() => {
            return Err(invalid("This database has no NaN or infinite numbers"));
        }
        _ if special => "-0e0".into(),
        SqlDialect::Sqlite if !text.contains(['.', 'e', 'E']) => format!("{text}.0"),
        _ => text,
    })
}
fn text_literal(value: &str, dialect: SqlDialect) -> Result<String> {
    if dialect == SqlDialect::Mysql {
        return Ok(format!(
            "CONVERT(X'{}' USING utf8mb4)",
            hex(value.as_bytes())
        ));
    }
    if value.contains('\0') && dialect != SqlDialect::ClickHouse {
        return Err(invalid("SQL text literal contains NUL"));
    }
    let quoted = value.replace('\'', "''");
    Ok(match dialect {
        SqlDialect::SqlServer => format!("N'{quoted}'"),
        SqlDialect::Postgres => format!("E'{}'", quoted.replace('\\', "\\\\")),
        SqlDialect::ClickHouse => {
            format!("'{}'", quoted.replace('\\', "\\\\").replace('\0', "\\0"))
        }
        _ => format!("'{quoted}'"),
    })
}
pub(crate) fn sql(value: &Value, dialect: SqlDialect) -> Result<String> {
    Ok(match value {
        Value::Null => "NULL".into(),
        Value::Bool(v) if dialect == SqlDialect::SqlServer => u8::from(*v).to_string(),
        Value::Bool(v) => if *v { "TRUE" } else { "FALSE" }.into(),
        Value::Integer(v) => v.to_string(),
        Value::Real(v) => real_literal(*v, dialect)?,
        Value::Decimal(v) if valid_decimal(v) => v.clone(),
        Value::Decimal(v)
            if dialect == SqlDialect::Postgres
                && matches!(v.as_str(), "NaN" | "Infinity" | "-Infinity") =>
        {
            format!("'{v}'::numeric")
        }
        Value::Decimal(_) => return Err(invalid("Invalid exact decimal representation")),
        Value::Binary(v) => match dialect {
            SqlDialect::Sqlite | SqlDialect::Mysql => format!("X'{}'", hex(v)),
            SqlDialect::Postgres => format!("decode('{}', 'hex')", hex(v)),
            SqlDialect::Duckdb | SqlDialect::ClickHouse => format!("unhex('{}')", hex(v)),
            SqlDialect::Oracle => format!("HEXTORAW('{}')", hex(v)),
            SqlDialect::SqlServer => format!("0x{}", hex(v)),
        },
        Value::Deferred { .. } => return Err(invalid("Deferred value was not resolved")),
        Value::FallbackText { .. } | Value::DeferredFallback { .. } => {
            return Err(unsafe_fallback());
        }
        Value::Unavailable {
            database_type,
            reason,
        } => return Err(unavailable(database_type, reason)),
        Value::Timestamp(value) if dialect == SqlDialect::Oracle => {
            format!("TIMESTAMP '{}'", value.replace('\'', "''"))
        }
        _ => text_literal(&plain(value)?, dialect)?,
    })
}
pub const SQL_EXPORT_TABLE_REQUIRED: &str = "Enter a table for SQL export.";

pub fn sql_export_table_error(table: &[String]) -> Option<&'static str> {
    let complete = matches!(table.len(), 1 | 2) && table.iter().all(|part| !part.is_empty());
    (!complete).then_some(SQL_EXPORT_TABLE_REQUIRED)
}
pub(crate) fn header(format: &ExportFormat, columns: &[Column]) -> Result<String> {
    match format {
        ExportFormat::Csv(options) => {
            options.validate()?;
            Ok(if options.header {
                format!(
                    "{}{}",
                    columns
                        .iter()
                        .map(|c| options.field(&c.name))
                        .collect::<Vec<_>>()
                        .join(&options.delimiter.to_string()),
                    options.line_break.as_str()
                )
            } else {
                String::new()
            })
        }
        ExportFormat::Json => Ok(format!(
            "{{\"columns\":{},\"rows\":[",
            serde_json::to_string(columns).map_err(|_| invalid("Invalid columns"))?
        )),
        ExportFormat::JsonLines => Ok(format!(
            "{{\"columns\":{}}}\n",
            serde_json::to_string(columns).map_err(|_| invalid("Invalid columns"))?
        )),
        ExportFormat::SqlInsert { table, dialect } => {
            if let Some(reason) = sql_export_table_error(table) {
                return Err(invalid(reason));
            }
            for part in table {
                identifier(part, *dialect)?;
            }
            for column in columns {
                identifier(&column.name, *dialect)?;
            }
            Ok(String::new())
        }
        ExportFormat::Xlsx => {
            if columns.len() > crate::xlsx::XLSX_MAX_COLUMNS {
                return Err(crate::xlsx::too_many_columns());
            }
            let cells = columns
                .iter()
                .map(|c| crate::xlsx::header_cell(&c.name))
                .collect::<Result<String>>()?;
            Ok(format!(
                "{}{}{cells}{}",
                crate::xlsx::SHEET_START,
                crate::xlsx::ROW_START,
                crate::xlsx::ROW_END
            ))
        }
    }
}
pub fn encode_row(
    format: &ExportFormat,
    columns: &[Column],
    row: &Row,
    first: bool,
) -> Result<String> {
    if row.len() != columns.len() {
        return Err(invalid("Export row does not match its schema"));
    }
    match format {
        ExportFormat::Csv(options) => Ok(format!(
            "{}{}",
            row.iter()
                .map(|v| options.value(v))
                .collect::<Result<Vec<_>>>()?
                .join(&options.delimiter.to_string()),
            options.line_break.as_str()
        )),
        ExportFormat::Json | ExportFormat::JsonLines => {
            let values = row.iter().map(json).collect::<Result<Vec<_>>>()?.join(",");
            Ok(match format {
                ExportFormat::Json => format!("{}[{}]", if first { "" } else { "," }, values),
                _ => format!("{{\"row\":[{values}]}}\n"),
            })
        }
        ExportFormat::SqlInsert { table, dialect } => Ok(format!(
            "INSERT INTO {} ({}) VALUES ({});\n",
            table
                .iter()
                .map(|s| identifier(s, *dialect))
                .collect::<Result<Vec<_>>>()?
                .join("."),
            columns
                .iter()
                .map(|c| identifier(&c.name, *dialect))
                .collect::<Result<Vec<_>>>()?
                .join(", "),
            row.iter()
                .map(|v| sql(v, *dialect))
                .collect::<Result<Vec<_>>>()?
                .join(", ")
        )),
        ExportFormat::Xlsx => Ok(format!(
            "{}{}{}",
            crate::xlsx::ROW_START,
            row.iter()
                .map(crate::xlsx::cell)
                .collect::<Result<String>>()?,
            crate::xlsx::ROW_END
        )),
    }
}
pub(crate) fn footer(format: &ExportFormat) -> &'static str {
    match format {
        ExportFormat::Json => "]}",
        ExportFormat::Xlsx => crate::xlsx::SHEET_END,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_number_keeps_its_value_in_the_literal_of_each_database() {
        for (value, dialect, expected) in [
            (f64::NAN, SqlDialect::Postgres, "'nan'::float8"),
            (f64::INFINITY, SqlDialect::Duckdb, "'inf'::DOUBLE"),
            (f64::NAN, SqlDialect::Oracle, "BINARY_DOUBLE_NAN"),
            (f64::NEG_INFINITY, SqlDialect::Sqlite, "-9e999"),
            (-0.0, SqlDialect::Mysql, "-0e0"),
            (0.1, SqlDialect::Oracle, "0.1d"),
            (0.1, SqlDialect::SqlServer, "0.1"),
        ] {
            assert_eq!(real_literal(value, dialect).unwrap(), expected);
        }
        for (value, dialect) in [
            (f64::NAN, SqlDialect::Mysql),
            (f64::NAN, SqlDialect::Sqlite),
            (f64::INFINITY, SqlDialect::SqlServer),
        ] {
            assert!(real_literal(value, dialect).is_err());
        }
    }
}
