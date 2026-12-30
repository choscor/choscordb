use super::column_kind::ColumnKind;
use super::stored_value::stored_value;
use choscordb_driver_api::{GridEditDriver, Value, lowercase_hex, real_text};
use choscordb_export::{SqlDialect, sql_literal};

const ORACLE_TEXT_CHARACTERS: usize = 1_000;
const ORACLE_TEXT_BYTES: usize = 4_000;
const ORACLE_RAW_BYTES: usize = 2_000;
const ORACLE_BLOB_PART: usize = 16_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WrittenColumn {
    pub(crate) name: String,
    pub(crate) sql_type: String,
    pub(crate) stored: Option<ColumnKind>,
    pub(crate) required: bool,
}

#[derive(Default)]
pub(crate) struct RowLiterals {
    pub(crate) values: Vec<String>,
    pub(crate) blobs: Vec<Vec<u8>>,
    pub(crate) earlier_blobs: usize,
    pub(crate) empty_as_null: bool,
}

fn literal(value: &Value, driver: GridEditDriver) -> Result<String, String> {
    sql_literal(value, SqlDialect::from(driver)).map_err(|error| format!("{}.", error.message))
}

fn sql_server(value: &Value, column: &WrittenColumn) -> Result<String, String> {
    let text = match value {
        Value::Decimal(_) => literal(value, GridEditDriver::SqlServer)?,
        Value::Real(real) if real.is_finite() => {
            let text = real_text(*real);
            if text.contains('e') {
                text
            } else {
                format!("{text}e0")
            }
        }
        Value::Timestamp(_) if matches!(column.sql_type.as_str(), "datetime" | "smalldatetime") => {
            let text = literal(value, GridEditDriver::SqlServer)?;
            return Ok(format!("CONVERT({}, {text}, 121)", column.sql_type));
        }
        _ => return literal(value, GridEditDriver::SqlServer),
    };
    Ok(format!("CAST({text} AS {})", column.sql_type))
}

fn duckdb(value: &Value, column: &WrittenColumn) -> Result<String, String> {
    let text = match value {
        Value::Real(value) => Value::Text(real_text(*value)),
        Value::Decimal(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text)
        | Value::Text(text) => Value::Text(text.clone()),
        _ => return literal(value, GridEditDriver::Duckdb),
    };
    let text = literal(&text, GridEditDriver::Duckdb)?;
    Ok(format!("CAST({text} AS {})", column.sql_type))
}

fn clickhouse(value: &Value, column: &WrittenColumn) -> Result<String, String> {
    match (value, column.stored) {
        (Value::Timestamp(text), Some(ColumnKind::Timestamp { digits, .. })) => {
            let text = text.strip_suffix("+00:00").unwrap_or(text);
            Ok(format!("toDateTime64('{text}', {digits}, 'UTC')"))
        }
        (Value::Decimal(text), _) => {
            literal(&Value::Text(text.clone()), GridEditDriver::ClickHouse)
        }
        _ => literal(value, GridEditDriver::ClickHouse),
    }
}

fn oracle_text(text: &str, column: &WrittenColumn) -> Result<String, String> {
    if text.len() <= ORACLE_TEXT_BYTES {
        return literal(&Value::Text(text.to_owned()), GridEditDriver::Oracle);
    }
    let characters: Vec<char> = text.chars().collect();
    let parts = characters
        .chunks(ORACLE_TEXT_CHARACTERS)
        .map(|part| {
            let part = Value::Text(part.iter().collect());
            literal(&part, GridEditDriver::Oracle).map(|part| format!("TO_CLOB({part})"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let joined = parts.join("||");
    Ok(match column.sql_type.as_str() {
        "XMLTYPE" => format!("XMLTYPE({joined})"),
        "JSON" => format!("JSON({joined})"),
        _ => joined,
    })
}

fn oracle_empty(column: &WrittenColumn, row: &mut RowLiterals) -> Result<String, String> {
    match column.sql_type.as_str() {
        "CLOB" | "NCLOB" => Ok("EMPTY_CLOB()".into()),
        "BLOB" => Ok("EMPTY_BLOB()".into()),
        _ if column.required => {
            Err("Oracle stores an empty value as NULL, and the column requires a value.".into())
        }
        _ => {
            row.empty_as_null = true;
            Ok("NULL".into())
        }
    }
}

fn oracle(value: &Value, column: &WrittenColumn, row: &mut RowLiterals) -> Result<String, String> {
    match value {
        Value::Text(text) if text.is_empty() => oracle_empty(column, row),
        Value::Binary(bytes) if bytes.is_empty() => oracle_empty(column, row),
        Value::Text(text) | Value::Json(text) => oracle_text(text, column),
        Value::Date(text) => Ok(format!("DATE '{text}'")),
        Value::Timestamp(text) => {
            let text = text.strip_suffix("+00:00").map_or_else(
                || text.clone(),
                |text| format!("{} +00:00", text.trim_end()),
            );
            literal(&Value::Timestamp(text), GridEditDriver::Oracle)
        }
        Value::Binary(bytes) if bytes.len() > ORACLE_RAW_BYTES => {
            row.blobs.push(bytes.clone());
            Ok(blob_name(row.earlier_blobs + row.blobs.len()))
        }
        _ => literal(value, GridEditDriver::Oracle),
    }
}

fn blob_name(number: usize) -> String {
    format!("choscordb_blob_{number}")
}

pub(crate) fn oracle_blob(number: usize, bytes: &[u8]) -> (String, String) {
    let name = blob_name(number);
    let mut fill = format!("DBMS_LOB.CREATETEMPORARY({name}, TRUE);");
    for part in bytes.chunks(ORACLE_BLOB_PART) {
        fill.push_str(&format!(
            " DBMS_LOB.WRITEAPPEND({name}, {}, HEXTORAW('{}'));",
            part.len(),
            lowercase_hex(part)
        ));
    }
    (format!("{name} BLOB;"), fill)
}

pub(crate) fn add_literal(
    row: &mut RowLiterals,
    value: &Value,
    column: &WrittenColumn,
    driver: GridEditDriver,
) -> Result<(), String> {
    let stored = match column.stored {
        Some(kind) => stored_value(value, kind, driver)?,
        None => value.clone(),
    };
    let text = match (driver, &stored) {
        (_, Value::Null) if column.required => {
            return Err("The new column requires a value.".into());
        }
        (_, Value::Null) => "NULL".to_owned(),
        (GridEditDriver::SqlServer, value) => sql_server(value, column)?,
        (GridEditDriver::Duckdb, value) => duckdb(value, column)?,
        (GridEditDriver::ClickHouse, value) => clickhouse(value, column)?,
        (GridEditDriver::Oracle, value) => oracle(value, column, row)?,
        (_, value) => literal(value, driver)?,
    };
    row.values.push(text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use GridEditDriver as D;

    fn column(sql_type: &str, stored: Option<ColumnKind>) -> WrittenColumn {
        WrittenColumn {
            name: "c".into(),
            sql_type: sql_type.into(),
            stored,
            required: false,
        }
    }

    fn text(driver: D, value: Value, column: &WrittenColumn) -> Result<String, String> {
        let mut row = RowLiterals::default();
        add_literal(&mut row, &value, column, driver)?;
        Ok(row.values.concat())
    }

    #[test]
    fn a_literal_states_its_type_where_a_row_list_would_guess() {
        let zoned = Some(ColumnKind::Timestamp {
            digits: 6,
            zone: true,
        });
        for (driver, value, column, expected) in [
            (
                D::SqlServer,
                Value::Decimal("1.5".into()),
                column("decimal(38,10)", None),
                "CAST(1.5 AS decimal(38,10))",
            ),
            (
                D::SqlServer,
                Value::Real(0.5),
                column("real", None),
                "CAST(0.5e0 AS real)",
            ),
            (
                D::SqlServer,
                Value::Timestamp("2024-02-03 00:00:00".into()),
                column("datetime", None),
                "CONVERT(datetime, N'2024-02-03 00:00:00', 121)",
            ),
            (
                D::Duckdb,
                Value::Text("[1, NULL]".into()),
                column("INTEGER[]", None),
                "CAST('[1, NULL]' AS INTEGER[])",
            ),
            (
                D::ClickHouse,
                Value::Timestamp("2024-02-03 07:00:00+07".into()),
                column("DateTime", zoned),
                "toDateTime64('2024-02-03 00:00:00', 6, 'UTC')",
            ),
            (
                D::ClickHouse,
                Value::Decimal("0.10".into()),
                column("Decimal(9, 2)", None),
                "'0.10'",
            ),
            (
                D::Oracle,
                Value::Timestamp("2024-02-03 07:00:00+07".into()),
                column("TIMESTAMP(9) WITH TIME ZONE", zoned),
                "TIMESTAMP '2024-02-03 00:00:00 +00:00'",
            ),
            (
                D::Oracle,
                Value::Text(String::new()),
                column("CLOB", None),
                "EMPTY_CLOB()",
            ),
        ] {
            assert_eq!(text(driver, value, &column).unwrap(), expected);
        }
    }

    #[test]
    fn oracle_receives_a_large_value_in_parts() {
        let long = "é'".repeat(1_500);
        let written = text(D::Oracle, Value::Text(long), &column("CLOB", None)).unwrap();
        assert_eq!(written.matches("TO_CLOB('").count(), 3);
        let mut row = RowLiterals::default();
        let blob = column("BLOB", None);
        add_literal(&mut row, &Value::Binary(vec![7; 20_000]), &blob, D::Oracle).unwrap();
        assert_eq!(row.values, ["choscordb_blob_1"]);
        let (declared, filled) = oracle_blob(1, &row.blobs[0]);
        assert_eq!(declared, "choscordb_blob_1 BLOB;");
        assert_eq!(filled.matches("WRITEAPPEND").count(), 2);
    }

    #[test]
    fn an_empty_text_in_oracle_is_counted_or_refused() {
        let mut row = RowLiterals::default();
        let name = column("VARCHAR2(20 CHAR)", None);
        add_literal(&mut row, &Value::Text(String::new()), &name, D::Oracle).unwrap();
        assert!(row.empty_as_null);
        let required = WrittenColumn {
            required: true,
            ..name
        };
        assert!(text(D::Oracle, Value::Text(String::new()), &required).is_err());
        assert!(text(D::Postgres, Value::Null, &required).is_err());
    }
}
