use crate::grid_edit::{
    INTEGER_RANGE, integer_fits, placeholder, quoted, typed_text, valid_qualified,
};
use crate::{EditStatement, GridEditDriver, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportConflict {
    Stop,
    Skip,
    Update,
    Replace,
}

impl ImportConflict {
    pub const ALL: [Self; 4] = [Self::Stop, Self::Skip, Self::Update, Self::Replace];

    pub fn code(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Skip => "skip",
            Self::Update => "update",
            Self::Replace => "replace",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Stop => "Stop at the first conflict",
            Self::Skip => "Skip rows that conflict",
            Self::Update => "Update rows with the same key",
            Self::Replace => "Replace rows that conflict",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|conflict| conflict.code() == code)
    }

    pub fn supported(self, driver: GridEditDriver) -> bool {
        match driver {
            GridEditDriver::Sqlite | GridEditDriver::Mysql => true,
            GridEditDriver::Postgres | GridEditDriver::SqlServer | GridEditDriver::Duckdb => {
                self != Self::Replace
            }
            GridEditDriver::ClickHouse => self == Self::Stop,
            GridEditDriver::Oracle => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportColumn {
    pub name: String,
    pub database_type: String,
    pub key: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowImportError {
    InvalidIdentifier,
    NoColumns,
    UnsupportedConflict,
    KeyNotMapped,
    RowShape,
    UnsupportedDriver,
    IntegerRange,
}

impl std::fmt::Display for RowImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidIdentifier => "The import target contains an invalid identifier.",
            Self::NoColumns => "Choose one or more columns to import.",
            Self::UnsupportedConflict => "This connection does not support the conflict policy.",
            Self::KeyNotMapped => {
                "Import all primary key columns to update rows with the same key."
            }
            Self::RowShape => "The import row does not match the import columns.",
            Self::UnsupportedDriver => "This connection cannot import files.",
            Self::IntegerRange => INTEGER_RANGE,
        })
    }
}

impl std::error::Error for RowImportError {}

pub fn quote_import_identifier(
    driver: GridEditDriver,
    name: &str,
) -> Result<String, RowImportError> {
    quoted(name, driver).map_err(|_| RowImportError::InvalidIdentifier)
}

pub fn row_import_driver(driver: GridEditDriver) -> Result<GridEditDriver, RowImportError> {
    match driver {
        GridEditDriver::Sqlite
        | GridEditDriver::Postgres
        | GridEditDriver::Mysql
        | GridEditDriver::SqlServer
        | GridEditDriver::Duckdb
        | GridEditDriver::ClickHouse => Ok(driver),
        GridEditDriver::Oracle => Err(RowImportError::UnsupportedDriver),
    }
}

fn checked_target(driver: GridEditDriver, qualified_name: &str) -> Result<(), RowImportError> {
    row_import_driver(driver)?;
    if valid_qualified(qualified_name, driver) {
        Ok(())
    } else {
        Err(RowImportError::InvalidIdentifier)
    }
}

fn quoted_names(
    driver: GridEditDriver,
    columns: &[ImportColumn],
) -> Result<Vec<String>, RowImportError> {
    if columns.is_empty() {
        return Err(RowImportError::NoColumns);
    }
    columns
        .iter()
        .map(|column| quote_import_identifier(driver, &column.name))
        .collect()
}

pub fn row_import_sql(
    driver: GridEditDriver,
    qualified_name: &str,
    columns: &[ImportColumn],
    key_columns: &[String],
    conflict: ImportConflict,
) -> Result<String, RowImportError> {
    checked_target(driver, qualified_name)?;
    if !conflict.supported(driver) {
        return Err(RowImportError::UnsupportedConflict);
    }
    let names = quoted_names(driver, columns)?;
    let tsql = driver == GridEditDriver::SqlServer;
    let values: Vec<String> = (1..=columns.len())
        .zip(columns)
        .map(|(position, column)| {
            let parameter = placeholder(driver, position);
            if tsql {
                crate::tsql::imported(column, parameter)
            } else {
                parameter
            }
        })
        .collect();
    let mysql = driver == GridEditDriver::Mysql;
    let verb = match conflict {
        ImportConflict::Replace => "REPLACE",
        ImportConflict::Skip if mysql => MYSQL_SKIP_VERB,
        _ => "INSERT",
    };
    let row = format!(
        "INTO {qualified_name} ({}) VALUES ({})",
        names.join(", "),
        values.join(", ")
    );
    let insert = format!("{verb} {row}");
    let suffix = match conflict {
        ImportConflict::Stop | ImportConflict::Replace => String::new(),
        ImportConflict::Skip if mysql => String::new(),
        ImportConflict::Skip if tsql => return Ok(crate::tsql::skip_duplicates(&row)),
        ImportConflict::Skip => " ON CONFLICT DO NOTHING".into(),
        ImportConflict::Update => {
            if key_columns.is_empty()
                || !key_columns
                    .iter()
                    .all(|key| columns.iter().any(|column| &column.name == key))
            {
                return Err(RowImportError::KeyNotMapped);
            }
            if tsql {
                return crate::tsql::merge(qualified_name, columns, &names, &values, key_columns)
                    .map_err(|_| RowImportError::InvalidIdentifier);
            }
            let updates: Vec<&String> = columns
                .iter()
                .zip(&names)
                .filter(|(column, _)| !key_columns.contains(&column.name))
                .map(|(_, name)| name)
                .collect();
            if mysql {
                let assignments: Vec<String> = if updates.is_empty() {
                    vec![format!("{0} = {0}", names[0])]
                } else {
                    updates
                        .iter()
                        .map(|name| format!("{name} = VALUES({name})"))
                        .collect()
                };
                format!(" ON DUPLICATE KEY UPDATE {}", assignments.join(", "))
            } else {
                let keys = key_columns
                    .iter()
                    .map(|key| quote_import_identifier(driver, key))
                    .collect::<Result<Vec<_>, _>>()?;
                if updates.is_empty() {
                    format!(" ON CONFLICT ({}) DO NOTHING", keys.join(", "))
                } else {
                    let assignments: Vec<String> = updates
                        .iter()
                        .map(|name| format!("{name} = excluded.{name}"))
                        .collect();
                    format!(
                        " ON CONFLICT ({}) DO UPDATE SET {}",
                        keys.join(", "),
                        assignments.join(", ")
                    )
                }
            }
        }
    };
    Ok(insert + &suffix)
}

const MYSQL_SKIP_VERB: &str = "INSERT IGNORE";

pub fn mysql_ignores_duplicates(sql: &str) -> bool {
    sql.strip_prefix(MYSQL_SKIP_VERB)
        .is_some_and(|rest| rest.starts_with(' '))
}

pub fn row_import_statement(
    driver: GridEditDriver,
    sql: &str,
    columns: &[ImportColumn],
    row: Vec<Option<String>>,
) -> Result<EditStatement, RowImportError> {
    if row.len() != columns.len() {
        return Err(RowImportError::RowShape);
    }
    Ok(EditStatement {
        sql: sql.to_owned(),
        params: row
            .into_iter()
            .zip(columns)
            .map(|(value, column)| match value {
                None => Ok(Value::Null),
                Some(text) => {
                    let value = typed_text(text, &column.database_type);
                    integer_fits(driver, &column.database_type, &value)
                        .then_some(value)
                        .ok_or(RowImportError::IntegerRange)
                }
            })
            .collect::<Result<_, _>>()?,
        expected_rows: None,
    })
}

pub fn import_text_type(driver: GridEditDriver) -> &'static str {
    match driver {
        GridEditDriver::ClickHouse => "Nullable(String)",
        _ => "TEXT",
    }
}

pub fn create_import_table_sql(
    driver: GridEditDriver,
    qualified_name: &str,
    columns: &[ImportColumn],
) -> Result<String, RowImportError> {
    checked_target(driver, qualified_name)?;
    let names = quoted_names(driver, columns)?;
    let definitions: Vec<String> = names
        .iter()
        .zip(columns)
        .map(|(name, column)| format!("{name} {}", column.database_type))
        .collect();
    let engine = if driver == GridEditDriver::ClickHouse {
        crate::clickhouse::table_engine(None)
    } else {
        String::new()
    };
    Ok(format!(
        "CREATE TABLE {qualified_name} ({}){engine}",
        definitions.join(", ")
    ))
}

pub fn drop_import_table_sql(
    driver: GridEditDriver,
    qualified_name: &str,
) -> Result<String, RowImportError> {
    checked_target(driver, qualified_name)?;
    Ok(format!("DROP TABLE {qualified_name}"))
}
