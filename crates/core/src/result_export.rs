use choscordb_driver_api::GridEditDriver;
use choscordb_export::{ExportFormat, SqlDialect, sql_export_table_error};

pub const RESULT_EXPORT_DESTINATION_REQUIRED: &str = "Choose a destination.";
pub const RESULT_EXPORT_FORMAT_UNSUPPORTED: &str = "Choose a supported format.";
pub const RESULT_EXPORT_DIALECT_UNSUPPORTED: &str = "Choose a supported SQL dialect.";

const DIALECTS: [(&str, &str); 7] = [
    ("sqlite", "SQLite"),
    ("postgres", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("oracle", "Oracle"),
    ("sqlserver", "SQL Server"),
    ("duckdb", "DuckDB"),
    ("clickhouse", "ClickHouse"),
];

pub fn result_export_dialects() -> &'static [(&'static str, &'static str)] {
    &DIALECTS
}

pub fn result_export_dialect(driver: &str) -> Option<&'static str> {
    GridEditDriver::from_id(driver).map(|driver| match driver {
        GridEditDriver::Sqlite => "sqlite",
        GridEditDriver::Postgres => "postgres",
        GridEditDriver::Mysql => "mysql",
        GridEditDriver::Oracle => "oracle",
        GridEditDriver::SqlServer => "sqlserver",
        GridEditDriver::Duckdb => "duckdb",
        GridEditDriver::ClickHouse => "clickhouse",
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultExportErrors {
    pub destination: Option<&'static str>,
    pub format: Option<&'static str>,
    pub dialect: Option<&'static str>,
    pub table: Option<&'static str>,
}

impl ResultExportErrors {
    pub fn first(&self) -> Option<&'static str> {
        self.destination
            .or(self.format)
            .or(self.dialect)
            .or(self.table)
    }
}

impl std::fmt::Display for ResultExportErrors {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.first().unwrap_or_default())
    }
}

pub fn plan_result_export(
    destination: &str,
    format: &str,
    table: Vec<String>,
    dialect: &str,
) -> Result<ExportFormat, ResultExportErrors> {
    let mut errors = ResultExportErrors {
        destination: destination
            .is_empty()
            .then_some(RESULT_EXPORT_DESTINATION_REQUIRED),
        ..Default::default()
    };
    let planned = match format {
        "csv" => Some(ExportFormat::Csv(Default::default())),
        "json" => Some(ExportFormat::Json),
        "jsonl" => Some(ExportFormat::JsonLines),
        "xlsx" => Some(ExportFormat::Xlsx),
        "sql" => {
            errors.table = sql_export_table_error(&table);
            let dialect = GridEditDriver::from_id(dialect).map(SqlDialect::from);
            if dialect.is_none() {
                errors.dialect = Some(RESULT_EXPORT_DIALECT_UNSUPPORTED);
            }
            dialect.map(|dialect| ExportFormat::SqlInsert { table, dialect })
        }
        _ => {
            errors.format = Some(RESULT_EXPORT_FORMAT_UNSUPPORTED);
            None
        }
    };
    match planned {
        Some(planned) if errors.first().is_none() => Ok(planned),
        _ => Err(errors),
    }
}
