use crate::object_action::{identity, quoted};
use choscordb_driver_api::{DriverError, ErrorKind, GridEditDriver};

fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerScript {
    Create,
    Edit,
    Drop,
}

impl TriggerScript {
    pub const ALL: [Self; 3] = [Self::Create, Self::Edit, Self::Drop];
    pub fn code(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Edit => "edit",
            Self::Drop => "drop",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "New trigger",
            Self::Edit => "Edit trigger",
            Self::Drop => "Drop trigger",
        }
    }
    pub fn needs_trigger(self) -> bool {
        self != Self::Create
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|script| script.code() == code)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriggerScriptRequest {
    pub driver: String,
    pub table_id: String,
    pub table_name: String,
    pub trigger: String,
    pub definition: String,
}

pub fn has_triggers(driver: &str) -> bool {
    let document = choscordb_driver_api::NosqlEngine::from_id(driver).is_some();
    !document && GridEditDriver::from_id(driver) != Some(GridEditDriver::ClickHouse)
}

#[derive(Clone, Copy)]
enum TriggerDialect {
    Postgres,
    Mysql,
    Sqlite,
    SqlServer,
}

fn dialect(driver: &str) -> Result<TriggerDialect, DriverError> {
    match GridEditDriver::from_id(driver) {
        Some(GridEditDriver::Postgres) => Ok(TriggerDialect::Postgres),
        Some(GridEditDriver::Mysql) => Ok(TriggerDialect::Mysql),
        Some(GridEditDriver::Sqlite) => Ok(TriggerDialect::Sqlite),
        Some(GridEditDriver::SqlServer) => Ok(TriggerDialect::SqlServer),
        Some(GridEditDriver::Duckdb) => Err(DriverError::new(
            ErrorKind::Unsupported,
            "DuckDB does not support triggers.",
        )),
        Some(GridEditDriver::ClickHouse) => Err(DriverError::new(
            ErrorKind::Unsupported,
            "ClickHouse does not support triggers. Use a materialized view.",
        )),
        Some(GridEditDriver::Oracle) | None => Err(DriverError::new(
            ErrorKind::Unsupported,
            "This connection cannot manage triggers.",
        )),
    }
}

fn drop_statement(dialect: TriggerDialect, schema: &str, table: &str, trigger: &str) -> String {
    match dialect {
        TriggerDialect::Postgres => format!(
            "DROP TRIGGER {} ON {}.{};",
            quoted(trigger, '"'),
            quoted(schema, '"'),
            quoted(table, '"')
        ),
        TriggerDialect::Mysql => format!(
            "DROP TRIGGER {}.{};",
            quoted(schema, '`'),
            quoted(trigger, '`')
        ),
        TriggerDialect::Sqlite | TriggerDialect::SqlServer => format!(
            "DROP TRIGGER {}.{};",
            quoted(schema, '"'),
            quoted(trigger, '"')
        ),
    }
}

fn create_template(dialect: TriggerDialect, schema: &str, table: &str) -> String {
    let trigger = format!("{table}_trigger");
    match dialect {
        TriggerDialect::Postgres => {
            let function = format!("{}.{}", quoted(schema, '"'), quoted(&trigger, '"'));
            format!(
                "CREATE OR REPLACE FUNCTION {function}() RETURNS trigger\nLANGUAGE plpgsql AS $$\nBEGIN\n  RETURN NEW;\nEND;\n$$;\n\nCREATE TRIGGER {} BEFORE INSERT OR UPDATE ON {}.{}\nFOR EACH ROW EXECUTE FUNCTION {function}();",
                quoted(&trigger, '"'),
                quoted(schema, '"'),
                quoted(table, '"')
            )
        }
        TriggerDialect::Mysql => format!(
            "CREATE TRIGGER {}.{} BEFORE INSERT ON {}.{}\nFOR EACH ROW\nBEGIN\n  SET @changed_at = NOW();\nEND;",
            quoted(schema, '`'),
            quoted(&trigger, '`'),
            quoted(schema, '`'),
            quoted(table, '`')
        ),
        TriggerDialect::Sqlite => format!(
            "CREATE TRIGGER {}.{} AFTER INSERT ON {}\nFOR EACH ROW\nBEGIN\n  SELECT NEW.rowid;\nEND;",
            quoted(schema, '"'),
            quoted(&trigger, '"'),
            quoted(table, '"')
        ),
        TriggerDialect::SqlServer => format!(
            "CREATE TRIGGER {}.{} ON {}.{}\nAFTER INSERT\nAS\nBEGIN\n  SET NOCOUNT ON;\nEND;",
            quoted(schema, '"'),
            quoted(&trigger, '"'),
            quoted(schema, '"'),
            quoted(table, '"')
        ),
    }
}

fn altered(definition: &str) -> Option<String> {
    let mut head = definition;
    loop {
        head = head.trim_start();
        if let Some(comment) = head.strip_prefix("--") {
            head = &comment[comment.find('\n')?..];
        } else if let Some(comment) = head.strip_prefix("/*") {
            head = &comment[comment.find("*/")? + 2..];
        } else {
            break;
        }
    }
    let start = definition.len() - head.len();
    let (verb, rest) = (head.get(..6)?, head.get(6..)?);
    (verb.eq_ignore_ascii_case("create") && rest.starts_with(char::is_whitespace)).then(|| {
        if rest
            .trim_start()
            .get(..3)
            .is_some_and(|word| word.eq_ignore_ascii_case("or "))
        {
            definition.to_owned()
        } else {
            format!("{}ALTER{rest}", &definition[..start])
        }
    })
}

pub fn trigger_script(
    script: TriggerScript,
    request: &TriggerScriptRequest,
) -> Result<String, DriverError> {
    let dialect = dialect(&request.driver)?;
    let (schema, table) = identity(&request.driver, &request.table_id, &request.table_name)
        .ok_or_else(|| invalid("The selected table has an invalid identity."))?;
    if script == TriggerScript::Create {
        return Ok(create_template(dialect, &schema, &table));
    }
    if request.trigger.is_empty() {
        return Err(invalid("Choose a trigger."));
    }
    let drop = drop_statement(dialect, &schema, &table, &request.trigger);
    if script == TriggerScript::Drop {
        return Ok(drop);
    }
    let definition = request.definition.trim().trim_end_matches(';').trim_end();
    if definition.is_empty() {
        return Err(invalid("The trigger definition is unavailable."));
    }
    if matches!(dialect, TriggerDialect::SqlServer) {
        return altered(definition)
            .map(|script| format!("{script};"))
            .ok_or_else(|| invalid("The trigger definition does not start with CREATE."));
    }
    let delimiter = match dialect {
        TriggerDialect::Postgres | TriggerDialect::SqlServer => None,
        TriggerDialect::Mysql => Some('`'),
        TriggerDialect::Sqlite => Some('"'),
    };
    if let Some(delimiter) = delimiter
        && !definition.starts_with(&format!("CREATE TRIGGER {}.", quoted(&schema, delimiter)))
    {
        return Err(invalid(
            "The trigger definition does not name the schema of its table.",
        ));
    }
    Ok(format!("{drop}\n\n{definition};"))
}
