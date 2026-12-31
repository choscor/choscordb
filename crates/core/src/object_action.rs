use choscordb_driver_api::{
    NosqlEngine, RecoveryHint, escape_object_part, failure_message, recovery_hint,
    unescape_object_part,
};
use choscordb_sql_language::{NosqlAction, nosql_action};
use serde_json::Value;

const MAX_NAME_UNITS: usize = 1024 * 1024;

pub const SCRIPT_SELECT_ROWS: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectAction {
    Drop,
    Rename,
    Truncate {
        cascade: bool,
        restart_identity: bool,
    },
    Clone {
        with_data: bool,
    },
}

impl ObjectAction {
    pub fn from_code(
        code: &str,
        cascade: bool,
        restart_identity: bool,
        with_data: bool,
    ) -> Option<Self> {
        Some(match code {
            "drop" => Self::Drop,
            "rename" => Self::Rename,
            "truncate" => Self::Truncate {
                cascade,
                restart_identity,
            },
            "clone" => Self::Clone { with_data },
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TruncateTraits {
    pub cascade: bool,
    pub restart_identity: bool,
}

pub fn truncate_traits(driver: &str) -> TruncateTraits {
    let postgres = driver == "postgres";
    TruncateTraits {
        cascade: postgres,
        restart_identity: postgres,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectActionStatement {
    pub statements: Vec<String>,
    pub sql: String,
    pub new_object_id: String,
    pub new_qualified_name: String,
}

impl ObjectActionStatement {
    fn new(statements: Vec<String>, new_object_id: String, new_qualified_name: String) -> Self {
        Self {
            sql: statements.join("\n"),
            statements,
            new_object_id,
            new_qualified_name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectScript {
    Create,
    Drop,
    Truncate,
    SelectRows,
}

impl ObjectScript {
    pub const ALL: [Self; 4] = [Self::Create, Self::Drop, Self::Truncate, Self::SelectRows];

    pub fn code(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Drop => "drop",
            Self::Truncate => "truncate",
            Self::SelectRows => "select",
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Create => "CREATE".into(),
            Self::Drop => "DROP".into(),
            Self::Truncate => "TRUNCATE".into(),
            Self::SelectRows => format!("SELECT {SCRIPT_SELECT_ROWS} rows"),
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|script| script.code() == code)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectScriptText {
    Sql(String),
    Ddl,
}

fn valid_name(name: &str, driver: &str, is_new: bool) -> bool {
    if name.is_empty()
        || (is_new && name.trim().is_empty())
        || name.encode_utf16().count() > MAX_NAME_UNITS
        || name.contains('\0')
    {
        return false;
    }
    match driver {
        "mysql" | "mariadb" => {
            name.encode_utf16().count() <= 64
                && !name.ends_with(' ')
                && name.chars().all(|character| character.len_utf16() == 1)
        }
        "postgres" => name.len() <= 63,
        "sqlserver" => name.encode_utf16().count() <= 128,
        "duckdb" | "clickhouse" => true,
        "sqlite" => !is_new || !name.to_ascii_lowercase().starts_with("sqlite_"),
        _ => NosqlEngine::from_id(driver).is_some(),
    }
}

pub(crate) fn quoted(name: &str, delimiter: char) -> String {
    let escaped = name.replace(delimiter, &format!("{delimiter}{delimiter}"));
    format!("{delimiter}{escaped}{delimiter}")
}

fn identifier(name: &str, driver: &str) -> String {
    match driver {
        "mysql" | "mariadb" => quoted(name, '`'),
        "clickhouse" => quoted(&name.replace('\\', "\\\\"), '"'),
        _ => quoted(name, '"'),
    }
}

fn quoted_part(input: &str, position: &mut usize) -> Option<String> {
    let tail = input.get(*position..)?;
    if !tail.starts_with('"') {
        return None;
    }
    *position += 1;
    let mut part = String::new();
    while let Some(character) = input.get(*position..)?.chars().next() {
        *position += character.len_utf8();
        if character != '"' {
            part.push(character);
            continue;
        }
        if input.get(*position..)?.starts_with('"') {
            part.push('"');
            *position += 1;
            continue;
        }
        return Some(part);
    }
    None
}

fn named_id_prefix(driver: &str) -> Option<&'static str> {
    match driver {
        "sqlserver" => Some("mssql"),
        "duckdb" => Some("duckdb"),
        "clickhouse" => Some("clickhouse"),
        _ => NosqlEngine::from_id(driver).map(|engine| engine.traits().id),
    }
}

fn names_relation(driver: &str, kind: &str) -> bool {
    matches!(kind, "table" | "view" | "sequence")
        || (driver == "clickhouse" && matches!(kind, "matview" | "dictionary"))
}

pub(crate) fn identity(
    driver: &str,
    object_id: &str,
    qualified_name: &str,
) -> Option<(String, String)> {
    if object_id.encode_utf16().count() > MAX_NAME_UNITS * 2
        || qualified_name.encode_utf16().count() > MAX_NAME_UNITS * 2
    {
        return None;
    }
    if driver == "postgres" {
        let mut id_parts = object_id.split(':');
        let (Some("pg"), Some("relation"), Some(oid), None) = (
            id_parts.next(),
            id_parts.next(),
            id_parts.next(),
            id_parts.next(),
        ) else {
            return None;
        };
        let number = oid.parse::<u32>().ok()?;
        if number == 0 || oid != number.to_string() {
            return None;
        }
        let mut position = 0;
        let schema = quoted_part(qualified_name, &mut position)?;
        if qualified_name.get(position..)?.starts_with('.') {
            position += 1;
        } else {
            return None;
        }
        let name = quoted_part(qualified_name, &mut position)?;
        if position != qualified_name.len()
            || !valid_name(&schema, driver, false)
            || !valid_name(&name, driver, false)
        {
            return None;
        }
        return Some((schema, name));
    }
    if let Some(prefix) = named_id_prefix(driver) {
        let mut parts = object_id.split(':');
        if parts.next()? != prefix || !names_relation(driver, parts.next()?) {
            return None;
        }
        let schema = unescape_object_part(parts.next()?)?;
        let name = unescape_object_part(parts.next()?)?;
        let valid = parts.next().is_none()
            && valid_name(&schema, driver, false)
            && valid_name(&name, driver, false);
        return valid.then_some((schema, name));
    }
    if !matches!(driver, "sqlite" | "mysql" | "mariadb") {
        return None;
    }
    let Value::Array(parts) = serde_json::from_str::<Value>(object_id).ok()? else {
        return None;
    };
    let [schema, name] = parts.as_slice() else {
        return None;
    };
    let (schema, name) = (schema.as_str()?, name.as_str()?);
    if !valid_name(schema, driver, false) || !valid_name(name, driver, false) {
        return None;
    }
    Some((schema.to_owned(), name.to_owned()))
}

pub fn clone_object_name(source: &str) -> String {
    format!("{source}_copy")
}

impl ObjectAction {
    fn nosql(self, new_name: &str) -> Result<NosqlAction<'_>, &'static str> {
        Ok(match self {
            Self::Drop => NosqlAction::Drop,
            Self::Rename => NosqlAction::Rename(new_name),
            Self::Truncate { cascade: true, .. } => {
                return Err("This connection does not support CASCADE for truncate.");
            }
            Self::Truncate {
                restart_identity: true,
                ..
            } => return Err("This connection does not support RESTART IDENTITY for truncate."),
            Self::Truncate { .. } => NosqlAction::Empty,
            Self::Clone { .. } => return Err("This connection does not support this action."),
        })
    }
}

fn renamed_id(object_id: &str, name: &str) -> String {
    let owner = object_id.rsplit_once(':').map_or("", |(owner, _)| owner);
    format!("{owner}:{}", escape_object_part(name))
}

fn qualified(schema: &str, name: &str, driver: &str) -> String {
    let (schema, name) = (identifier(schema, driver), identifier(name, driver));
    format!("{schema}.{name}")
}

fn relation_keyword(driver: &str, kind: &str, relation_subtype: &str) -> &'static str {
    match relation_subtype {
        "dictionary" => "DICTIONARY",
        "materialized_view" if driver == "clickhouse" => "VIEW",
        "materialized_view" => "MATERIALIZED VIEW",
        "foreign_table" => "FOREIGN TABLE",
        _ if kind == "table" => "TABLE",
        _ if kind == "sequence" => "SEQUENCE",
        _ => "VIEW",
    }
}

fn supported_relation(driver: &str, kind: &str, relation_subtype: &str) -> bool {
    matches!(
        (driver, kind, relation_subtype),
        (_, _, "")
            | ("postgres", "view", "materialized_view")
            | ("postgres", "table", "foreign_table")
            | ("mariadb", "table", "system_versioned")
            | ("clickhouse", "view", "materialized_view" | "dictionary")
    )
}

fn nosql_statement(
    engine: NosqlEngine,
    action: NosqlAction<'_>,
    kind: &str,
    object_id: &str,
    qualified_name: &str,
) -> Result<ObjectActionStatement, &'static str> {
    let driver = engine.traits().id;
    let (schema, name) = identity(driver, object_id, qualified_name)
        .ok_or("The selected object has an invalid identity.")?;
    let (object, new_name) = match action {
        NosqlAction::Rename(new_name) if !valid_name(new_name, driver, true) => {
            return Err("Enter a valid unqualified object name.");
        }
        NosqlAction::Rename(new_name) if new_name == name => {
            return Err("Enter a different object name.");
        }
        NosqlAction::Rename(new_name) => (renamed_id(object_id, new_name), new_name),
        _ => (String::new(), name.as_str()),
    };
    let target = qualified(&schema, new_name, driver);
    let statement = nosql_action(engine, action, kind == "view", &[schema, name.clone()])?;
    Ok(ObjectActionStatement::new(vec![statement], object, target))
}

pub(crate) fn nosql_read(
    engine: NosqlEngine,
    kind: &str,
    object_id: &str,
    qualified_name: &str,
    limit: Option<u32>,
) -> Result<String, &'static str> {
    let read = NosqlAction::Read { limit };
    nosql_statement(engine, read, kind, object_id, qualified_name).map(|statement| statement.sql)
}

fn nosql_availability(
    engine: NosqlEngine,
    action: NosqlAction<'_>,
    kind: &str,
    relation_subtype: &str,
) -> Result<(), &'static str> {
    if !matches!(kind, "table" | "view") {
        return Err("This connection does not support this action.");
    }
    let name = match relation_subtype {
        "key_prefix" => "prefix:*",
        _ => "*",
    };
    let target = [String::from("db0"), String::from(name)];
    nosql_action(engine, action, kind == "view", &target).map(drop)
}

fn clone_availability(driver: &str) -> Result<(), &'static str> {
    match driver {
        "sqlite" => Err("SQLite cannot clone a table with its keys and indexes."),
        "duckdb" => Err("DuckDB cannot clone a table with its keys and indexes."),
        "sqlserver" => Err("SQL Server cannot clone a table with its keys and indexes."),
        _ => Ok(()),
    }
}

pub fn object_action_availability(
    action: ObjectAction,
    driver: &str,
    kind: &str,
    relation_subtype: &str,
) -> Result<(), &'static str> {
    if !matches!(kind, "table" | "view" | "sequence") {
        return Err("Only tables, views and sequences support this action.");
    }
    if let Some(engine) = NosqlEngine::from_id(driver) {
        return nosql_availability(engine, action.nosql("c")?, kind, relation_subtype);
    }
    if !matches!(
        driver,
        "sqlite" | "postgres" | "mysql" | "mariadb" | "sqlserver" | "duckdb" | "clickhouse"
    ) {
        return Err("This connection does not support this action.");
    }
    if kind == "sequence" && !matches!(driver, "mariadb" | "sqlserver" | "duckdb") {
        return Err("This connection does not support sequence actions.");
    }
    if !supported_relation(driver, kind, relation_subtype) {
        return Err("The selected relation type is not supported.");
    }
    match action {
        ObjectAction::Rename if driver == "sqlite" && kind == "view" => {
            Err("SQLite does not support renaming views directly.")
        }
        ObjectAction::Rename if driver == "sqlserver" && kind == "view" => Err(
            "SQL Server keeps the old name in the definition of a renamed view. Drop the view and create it again.",
        ),
        ObjectAction::Rename if driver == "duckdb" && kind == "sequence" => {
            Err("DuckDB does not support renaming sequences.")
        }
        ObjectAction::Truncate { .. } | ObjectAction::Clone { .. }
            if kind != "table" || !relation_subtype.is_empty() =>
        {
            Err("Only tables support this action.")
        }
        ObjectAction::Clone { .. } => clone_availability(driver),
        _ => Ok(()),
    }
}

fn truncate_statement(driver: &str, table: &str, cascade: bool, restart_identity: bool) -> String {
    if driver == "sqlite" {
        return format!("DELETE FROM {table};");
    }
    let restart = if restart_identity {
        " RESTART IDENTITY"
    } else {
        ""
    };
    let cascade = if cascade { " CASCADE" } else { "" };
    format!("TRUNCATE TABLE {table}{restart}{cascade};")
}

fn clone_statements(driver: &str, original: &str, target: &str, with_data: bool) -> Vec<String> {
    let (create, copies) = match driver {
        "mysql" | "mariadb" => (format!("CREATE TABLE {target} LIKE {original};"), ""),
        "clickhouse" => (format!("CREATE TABLE {target} AS {original};"), ""),
        _ => (
            format!("CREATE TABLE {target} (LIKE {original} INCLUDING ALL);"),
            " OVERRIDING SYSTEM VALUE",
        ),
    };
    let mut statements = vec![create];
    if with_data {
        statements.push(format!(
            "INSERT INTO {target}{copies} SELECT * FROM {original};"
        ));
    }
    statements
}

fn rename_statement(
    driver: &str,
    keyword: &str,
    original: &str,
    target: &str,
    target_name: &str,
) -> String {
    match driver {
        "mysql" | "mariadb" => format!("RENAME TABLE {original} TO {target};"),
        "clickhouse" if keyword == "DICTIONARY" => {
            format!("RENAME DICTIONARY {original} TO {target};")
        }
        "clickhouse" => format!("RENAME TABLE {original} TO {target};"),
        "sqlserver" => format!(
            "EXEC sp_rename N'{}', N'{}';",
            original.replace('\'', "''"),
            target_name.replace('\'', "''")
        ),
        _ => format!(
            "ALTER {keyword} {original} RENAME TO {};",
            identifier(target_name, driver)
        ),
    }
}

pub fn prepare_object_action(
    action: ObjectAction,
    driver: &str,
    kind: &str,
    object_id: &str,
    qualified_name: &str,
    new_name: &str,
    relation_subtype: &str,
) -> Result<ObjectActionStatement, &'static str> {
    object_action_availability(action, driver, kind, relation_subtype)?;
    if let Some(engine) = NosqlEngine::from_id(driver) {
        let action = action.nosql(new_name)?;
        return nosql_statement(engine, action, kind, object_id, qualified_name);
    }
    let (schema, old_name) = identity(driver, object_id, qualified_name)
        .ok_or("The selected object has an invalid identity.")?;
    let mysql = matches!(driver, "mysql" | "mariadb");
    let clickhouse = driver == "clickhouse";
    let original = qualified(&schema, &old_name, driver);
    let keyword = relation_keyword(driver, kind, relation_subtype);
    let truncate = truncate_traits(driver);
    let target_name = match action {
        ObjectAction::Drop => {
            return Ok(ObjectActionStatement::new(
                vec![format!("DROP {keyword} {original};")],
                String::new(),
                original,
            ));
        }
        ObjectAction::Truncate {
            cascade,
            restart_identity,
        } => {
            if cascade && !truncate.cascade {
                return Err("This connection does not support CASCADE for truncate.");
            }
            if restart_identity && !truncate.restart_identity {
                return Err("This connection does not support RESTART IDENTITY for truncate.");
            }
            let sql = truncate_statement(driver, &original, cascade, restart_identity);
            return Ok(ObjectActionStatement::new(
                vec![sql],
                String::new(),
                original,
            ));
        }
        ObjectAction::Rename | ObjectAction::Clone { .. } => new_name,
    };
    if !valid_name(target_name, driver, true) {
        return Err("Enter a valid unqualified object name.");
    }
    if target_name == old_name {
        return Err("Enter a different object name.");
    }
    let target = qualified(&schema, target_name, driver);
    let named_id = || renamed_id(object_id, target_name);
    let json_id = || serde_json::json!([schema, target_name]).to_string();
    if let ObjectAction::Clone { with_data } = action {
        let new_object_id = if mysql {
            json_id()
        } else if clickhouse {
            named_id()
        } else {
            String::new()
        };
        return Ok(ObjectActionStatement::new(
            clone_statements(driver, &original, &target, with_data),
            new_object_id,
            target,
        ));
    }
    let sql = rename_statement(driver, keyword, &original, &target, target_name);
    let new_object_id = if driver == "postgres" {
        object_id.to_owned()
    } else if named_id_prefix(driver).is_some() {
        named_id()
    } else {
        json_id()
    };
    Ok(ObjectActionStatement::new(vec![sql], new_object_id, target))
}

pub fn object_script_availability(
    script: ObjectScript,
    driver: &str,
    kind: &str,
    relation_subtype: &str,
) -> Result<(), &'static str> {
    let reads = matches!(script, ObjectScript::Create | ObjectScript::SelectRows);
    if let Some(engine) = NosqlEngine::from_id(driver).filter(|_| reads) {
        return nosql_availability(
            engine,
            NosqlAction::Read { limit: None },
            kind,
            relation_subtype,
        );
    }
    match script {
        ObjectScript::Create | ObjectScript::Drop => {
            object_action_availability(ObjectAction::Drop, driver, kind, relation_subtype)
        }
        ObjectScript::Truncate => object_action_availability(
            ObjectAction::Truncate {
                cascade: false,
                restart_identity: false,
            },
            driver,
            kind,
            relation_subtype,
        ),
        ObjectScript::SelectRows if kind == "sequence" => {
            Err("Only tables and views support this script.")
        }
        ObjectScript::SelectRows => {
            object_action_availability(ObjectAction::Drop, driver, kind, relation_subtype)
        }
    }
}

pub fn object_script(
    script: ObjectScript,
    driver: &str,
    kind: &str,
    object_id: &str,
    qualified_name: &str,
    relation_subtype: &str,
) -> Result<ObjectScriptText, &'static str> {
    object_script_availability(script, driver, kind, relation_subtype)?;
    let action = match script {
        ObjectScript::Create => {
            identity(driver, object_id, qualified_name)
                .ok_or("The selected object has an invalid identity.")?;
            return Ok(ObjectScriptText::Ddl);
        }
        ObjectScript::Drop => ObjectAction::Drop,
        ObjectScript::Truncate => ObjectAction::Truncate {
            cascade: false,
            restart_identity: false,
        },
        ObjectScript::SelectRows if let Some(engine) = NosqlEngine::from_id(driver) => {
            let limit = Some(SCRIPT_SELECT_ROWS);
            return nosql_read(engine, kind, object_id, qualified_name, limit)
                .map(ObjectScriptText::Sql);
        }
        ObjectScript::SelectRows => {
            let original = prepare_object_action(
                ObjectAction::Drop,
                driver,
                kind,
                object_id,
                qualified_name,
                "",
                relation_subtype,
            )?
            .new_qualified_name;
            return Ok(ObjectScriptText::Sql(if driver == "sqlserver" {
                format!("SELECT TOP ({SCRIPT_SELECT_ROWS}) * FROM {original};")
            } else {
                format!("SELECT * FROM {original} LIMIT {SCRIPT_SELECT_ROWS};")
            }));
        }
    };
    prepare_object_action(
        action,
        driver,
        kind,
        object_id,
        qualified_name,
        "",
        relation_subtype,
    )
    .map(|statement| ObjectScriptText::Sql(statement.sql))
}

pub fn object_display_identity(object_id: &str, qualified_name: &str) -> (Option<String>, String) {
    if let Ok(parts) = serde_json::from_str::<Vec<String>>(object_id)
        && let Some(name) = parts.last().filter(|name| !name.is_empty())
    {
        return (
            parts.first().filter(|_| parts.len() >= 2).cloned(),
            name.clone(),
        );
    }
    let Some(mut parts) = unquoted_name_parts(qualified_name) else {
        return (None, qualified_name.to_owned());
    };
    let schema = parts.first().filter(|_| parts.len() >= 2).cloned();
    (schema, parts.pop().unwrap_or_default())
}

fn unquoted_name_parts(qualified_name: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut quote = None;
    let mut chars = qualified_name.chars().peekable();
    while let Some(character) = chars.next() {
        if let Some(delimiter) = quote {
            if character == delimiter {
                if chars.peek() == Some(&delimiter) {
                    chars.next();
                    part.push(delimiter);
                } else {
                    quote = None;
                }
            } else {
                part.push(character);
            }
        } else if (character == '\"' || character == '`') && part.is_empty() {
            quote = Some(character);
        } else if character == '.' {
            parts.push(std::mem::take(&mut part));
        } else {
            part.push(character);
        }
    }
    if quote.is_some() {
        return None;
    }
    parts.push(part);
    Some(parts)
}

pub fn object_display_name(qualified_name: &str) -> String {
    unquoted_name_parts(qualified_name)
        .map_or_else(|| qualified_name.to_owned(), |parts| parts.join("."))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectActionGate {
    pub another_action_active: bool,
    pub connection_available: bool,
    pub object_current: bool,
    pub database_work_active: bool,
    pub inspection_active: bool,
    pub object_data_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectActionRefusal {
    Wait(String),
    Failed(String),
}

pub fn object_action_refusal(gate: ObjectActionGate) -> Option<ObjectActionRefusal> {
    use ObjectActionRefusal::{Failed, Wait};
    if gate.another_action_active {
        Some(Wait(
            "Finish the current object action and navigator refresh before trying again.".into(),
        ))
    } else if !gate.connection_available {
        Some(Failed(failure_message(
            "The selected connection is no longer available",
            "",
            RecoveryHint::ReconnectAndRefreshNavigator,
        )))
    } else if !gate.object_current {
        Some(Wait(format!(
            "The selected object changed. {}",
            recovery_hint(RecoveryHint::RefreshNavigator)
        )))
    } else if gate.database_work_active {
        Some(Wait(
            "Finish or cancel active database work and pending edits before changing this object."
                .into(),
        ))
    } else if gate.inspection_active {
        Some(Wait(
            "Finish the active object inspection before changing this object.".into(),
        ))
    } else if gate.object_data_active {
        Some(Wait(
            "Finish or cancel active object data work and pending edits before changing this object."
                .into(),
        ))
    } else {
        None
    }
}
