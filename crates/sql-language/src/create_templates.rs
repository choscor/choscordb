use choscordb_driver_api::{DriverError, ErrorKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateTemplate {
    Table,
    View,
    Function,
    Procedure,
    Schema,
}

impl CreateTemplate {
    pub const ALL: [Self; 5] = [
        Self::Table,
        Self::View,
        Self::Function,
        Self::Procedure,
        Self::Schema,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::View => "view",
            Self::Function => "function",
            Self::Procedure => "procedure",
            Self::Schema => "schema",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Table => "New table",
            Self::View => "New view",
            Self::Function => "New function",
            Self::Procedure => "New procedure",
            Self::Schema => "New schema",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|template| template.code() == code)
    }
}

pub fn create_template_parent(parent_kind: &str) -> Option<bool> {
    match parent_kind {
        "connection" | "database" => Some(false),
        "schema" => Some(true),
        _ => None,
    }
}

pub fn create_template_unavailable(template: CreateTemplate, driver: &str) -> Option<&'static str> {
    match driver {
        "postgres" | "mysql" | "mariadb" | "sqlserver" => None,
        "oracle" if template == CreateTemplate::Schema => {
            Some("Oracle makes a schema for each user. Create a user to get a new schema.")
        }
        "oracle" => None,
        "sqlite" if matches!(template, CreateTemplate::Table | CreateTemplate::View) => None,
        "sqlite" => Some("SQLite does not support this object type."),
        "duckdb" if template == CreateTemplate::Procedure => {
            Some("DuckDB does not support procedures.")
        }
        "duckdb" => None,
        "clickhouse" if template == CreateTemplate::Procedure => {
            Some("ClickHouse does not support procedures.")
        }
        "clickhouse" => None,
        _ => Some("This connection does not support this object type."),
    }
}

fn clickhouse_template(template: CreateTemplate, prefix: &str) -> Option<String> {
    match template {
        CreateTemplate::Table => Some(format!(
            "CREATE TABLE {prefix}new_table (\n  id UInt64,\n  created_at DateTime DEFAULT now()\n)\nENGINE = MergeTree\nORDER BY id;"
        )),
        CreateTemplate::Function => {
            Some("CREATE FUNCTION new_function AS (value) -> value + 1;".into())
        }
        CreateTemplate::Schema => Some("CREATE DATABASE new_database;".into()),
        CreateTemplate::View | CreateTemplate::Procedure => None,
    }
}

fn parent_prefix(
    template: CreateTemplate,
    parent_kind: &str,
    parent_qualified: &str,
) -> Result<String, DriverError> {
    let invalid = |message| DriverError::new(ErrorKind::InvalidInput, message);
    let qualify = create_template_parent(parent_kind)
        .ok_or_else(|| invalid("Select a connection, database or schema to create an object."))?;
    if qualify && (parent_qualified.is_empty() || parent_qualified.contains('\0')) {
        return Err(invalid("The selected schema has an invalid name."));
    }
    Ok(if qualify && template != CreateTemplate::Schema {
        format!("{parent_qualified}.")
    } else {
        String::new()
    })
}

pub fn create_template(
    template: CreateTemplate,
    driver: &str,
    parent_kind: &str,
    parent_qualified: &str,
) -> Result<String, DriverError> {
    if let Some(reason) = create_template_unavailable(template, driver) {
        return Err(DriverError::new(ErrorKind::Unsupported, reason));
    }
    let prefix = parent_prefix(template, parent_kind, parent_qualified)?;
    let mysql = matches!(driver, "mysql" | "mariadb");
    let oracle = driver == "oracle";
    let tsql = driver == "sqlserver";
    if driver == "clickhouse"
        && let Some(sql) = clickhouse_template(template, &prefix)
    {
        return Ok(sql);
    }
    Ok(match template {
        CreateTemplate::Table => {
            let key = match driver {
                "postgres" => "id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY",
                "oracle" => "id NUMBER GENERATED ALWAYS AS IDENTITY PRIMARY KEY",
                "sqlite" => "id INTEGER PRIMARY KEY",
                "duckdb" => "id BIGINT PRIMARY KEY",
                "sqlserver" => "id BIGINT IDENTITY(1, 1) PRIMARY KEY",
                _ => "id BIGINT AUTO_INCREMENT PRIMARY KEY",
            };
            format!("CREATE TABLE {prefix}new_table (\n  {key}\n);")
        }
        CreateTemplate::View if oracle => {
            format!("CREATE OR REPLACE VIEW {prefix}new_view AS\nSELECT 1 AS id FROM dual;")
        }
        CreateTemplate::View => format!("CREATE VIEW {prefix}new_view AS\nSELECT 1 AS value;"),
        CreateTemplate::Function if oracle => format!(
            "CREATE OR REPLACE FUNCTION {prefix}new_function\nRETURN NUMBER\nIS\nBEGIN\n  RETURN 1;\nEND;\n/"
        ),
        CreateTemplate::Function if driver == "duckdb" => {
            format!("CREATE FUNCTION {prefix}new_function(value) AS value + 1;")
        }
        CreateTemplate::Function if tsql => format!(
            "CREATE FUNCTION {prefix}new_function()\nRETURNS INT\nAS\nBEGIN\n  RETURN 1;\nEND;"
        ),
        CreateTemplate::Function if mysql => {
            format!("CREATE FUNCTION {prefix}new_function()\nRETURNS INT\nDETERMINISTIC\nRETURN 1;")
        }
        CreateTemplate::Function => format!(
            "CREATE FUNCTION {prefix}new_function()\nRETURNS integer\nLANGUAGE sql\nAS $$\n  SELECT 1;\n$$;"
        ),
        CreateTemplate::Procedure if oracle => format!(
            "CREATE OR REPLACE PROCEDURE {prefix}new_procedure\nIS\nBEGIN\n  NULL;\nEND;\n/"
        ),
        CreateTemplate::Procedure if tsql => format!(
            "CREATE PROCEDURE {prefix}new_procedure\nAS\nBEGIN\n  SET NOCOUNT ON;\n  SELECT 1 AS value;\nEND;"
        ),
        CreateTemplate::Procedure if mysql => {
            format!("CREATE PROCEDURE {prefix}new_procedure()\nSELECT 1;")
        }
        CreateTemplate::Procedure => format!(
            "CREATE PROCEDURE {prefix}new_procedure()\nLANGUAGE sql\nAS $$\n  SELECT 1;\n$$;"
        ),
        CreateTemplate::Schema if mysql => "CREATE DATABASE new_database;".into(),
        CreateTemplate::Schema => "CREATE SCHEMA new_schema;".into(),
    })
}
