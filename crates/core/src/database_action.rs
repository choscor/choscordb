use choscordb_driver_api::{ErrorKind, GridEditDriver, quote_import_identifier};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseActionField {
    Action,
    Name,
    NewName,
    Encoding,
    Collation,
    Confirmation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseActionError {
    pub field: DatabaseActionField,
    pub missing: bool,
    pub kind: ErrorKind,
    pub message: String,
}

impl DatabaseActionError {
    fn invalid(field: DatabaseActionField, message: impl Into<String>) -> Self {
        Self {
            field,
            missing: false,
            kind: ErrorKind::InvalidInput,
            message: message.into(),
        }
    }
    fn missing(field: DatabaseActionField, message: impl Into<String>) -> Self {
        Self {
            missing: true,
            ..Self::invalid(field, message)
        }
    }
    fn unsupported(field: DatabaseActionField, message: &str) -> Self {
        Self {
            kind: ErrorKind::Unsupported,
            ..Self::invalid(field, message)
        }
    }
}

const SWITCH_FIRST: &str = "Switch to another database before you rename or drop this one.";
const SETTING_RULE: &str =
    "An encoding or a collation has only letters, digits, dots, hyphens, underscores and @.";
const MAX_SETTING_CHARS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseActionKind {
    Create,
    Rename,
    Drop,
}

impl DatabaseActionKind {
    pub const ALL: [Self; 3] = [Self::Create, Self::Rename, Self::Drop];
    pub fn code(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Rename => "rename",
            Self::Drop => "drop",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "New database",
            Self::Rename => "Rename database",
            Self::Drop => "Drop database",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
    pub fn for_request(code: &str) -> Result<Self, DatabaseActionError> {
        Self::from_code(code).ok_or_else(|| {
            DatabaseActionError::missing(DatabaseActionField::Action, "Choose a database action.")
        })
    }
    pub fn fields(self, driver_id: &str) -> DatabaseActionFields {
        let driver = GridEditDriver::from_id(driver_id);
        DatabaseActionFields {
            existing: self != Self::Create,
            new_name: self == Self::Rename,
            encoding: self == Self::Create
                && matches!(
                    driver,
                    Some(GridEditDriver::Postgres | GridEditDriver::Mysql)
                ),
            collation: self == Self::Create && driver != Some(GridEditDriver::ClickHouse),
            confirmation: self == Self::Drop,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DatabaseActionFields {
    pub existing: bool,
    pub new_name: bool,
    pub encoding: bool,
    pub collation: bool,
    pub confirmation: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseActionRequest {
    pub driver: String,
    pub kind: DatabaseActionKind,
    pub current: String,
    pub name: String,
    pub new_name: String,
    pub encoding: String,
    pub collation: String,
    pub confirmation: String,
}

fn driver(name: &str) -> Result<GridEditDriver, DatabaseActionError> {
    match GridEditDriver::from_id(name) {
        Some(GridEditDriver::Sqlite) => Err(DatabaseActionError::unsupported(
            DatabaseActionField::Action,
            "SQLite keeps each database in its own file. Create, rename or delete the file instead.",
        )),
        Some(GridEditDriver::Duckdb) => Err(DatabaseActionError::unsupported(
            DatabaseActionField::Action,
            "DuckDB keeps each database in its own file. Create, rename or delete the file instead.",
        )),
        Some(
            driver @ (GridEditDriver::Postgres
            | GridEditDriver::Mysql
            | GridEditDriver::SqlServer
            | GridEditDriver::ClickHouse),
        ) => Ok(driver),
        Some(GridEditDriver::Oracle) | None => Err(DatabaseActionError::unsupported(
            DatabaseActionField::Action,
            "This connection cannot manage databases.",
        )),
    }
}

fn name(
    driver: GridEditDriver,
    field: DatabaseActionField,
    text: &str,
) -> Result<String, DatabaseActionError> {
    if text.trim().is_empty() {
        return Err(DatabaseActionError::missing(
            field,
            "Enter a database name.",
        ));
    }
    if driver == GridEditDriver::SqlServer {
        if text.encode_utf16().count() > 128 {
            return Err(DatabaseActionError::invalid(
                field,
                "A database name has at most 128 characters.",
            ));
        }
    } else if driver != GridEditDriver::ClickHouse && text.len() > 63 {
        return Err(DatabaseActionError::invalid(
            field,
            "A database name has at most 63 bytes.",
        ));
    }
    quote_import_identifier(driver, text).map_err(|_| {
        DatabaseActionError::invalid(field, "A database name cannot contain a NUL character.")
    })
}

fn setting(field: DatabaseActionField, text: &str) -> Result<Option<&str>, DatabaseActionError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let valid = text.chars().count() <= MAX_SETTING_CHARS
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@'));
    valid
        .then_some(Some(text))
        .ok_or_else(|| DatabaseActionError::invalid(field, SETTING_RULE))
}

fn create_database(
    driver: GridEditDriver,
    quoted: &str,
    request: &DatabaseActionRequest,
) -> Result<String, DatabaseActionError> {
    let encoding = setting(DatabaseActionField::Encoding, &request.encoding)?;
    let collation = setting(DatabaseActionField::Collation, &request.collation)?;
    let mut sql = format!("CREATE DATABASE {quoted}");
    match driver {
        GridEditDriver::Mysql => {
            if let Some(encoding) = encoding {
                sql.push_str(&format!(" CHARACTER SET {encoding}"));
            }
            if let Some(collation) = collation {
                sql.push_str(&format!(" COLLATE {collation}"));
            }
        }
        GridEditDriver::SqlServer => {
            if encoding.is_some() {
                return Err(DatabaseActionError::unsupported(
                    DatabaseActionField::Encoding,
                    "SQL Server has no database encoding. Enter a collation instead.",
                ));
            }
            if let Some(collation) = collation {
                sql.push_str(&format!(" COLLATE {collation}"));
            }
        }
        GridEditDriver::ClickHouse => {
            if encoding.is_some() || collation.is_some() {
                let field = if encoding.is_some() {
                    DatabaseActionField::Encoding
                } else {
                    DatabaseActionField::Collation
                };
                return Err(DatabaseActionError::unsupported(
                    field,
                    "ClickHouse has no database encoding or collation. Leave these fields empty.",
                ));
            }
        }
        _ => {
            if encoding.is_some() || collation.is_some() {
                sql.push_str(" TEMPLATE template0");
            }
            if let Some(encoding) = encoding {
                sql.push_str(&format!(" ENCODING '{encoding}'"));
            }
            if let Some(collation) = collation {
                sql.push_str(&format!(" LC_COLLATE '{collation}' LC_CTYPE '{collation}'"));
            }
        }
    }
    sql.push(';');
    Ok(sql)
}

fn rename_database(
    driver: GridEditDriver,
    quoted: &str,
    request: &DatabaseActionRequest,
) -> Result<String, DatabaseActionError> {
    if driver == GridEditDriver::Mysql {
        return Err(DatabaseActionError::unsupported(
            DatabaseActionField::Action,
            "MySQL and MariaDB cannot rename a database.",
        ));
    }
    if request.name == request.current {
        return Err(DatabaseActionError::invalid(
            DatabaseActionField::Name,
            SWITCH_FIRST,
        ));
    }
    let new_name = name(driver, DatabaseActionField::NewName, &request.new_name)?;
    if request.new_name == request.name {
        return Err(DatabaseActionError::invalid(
            DatabaseActionField::NewName,
            "Enter a new name that is different from the old name.",
        ));
    }
    Ok(if driver == GridEditDriver::SqlServer {
        format!("ALTER DATABASE {quoted} MODIFY NAME = {new_name};")
    } else if driver == GridEditDriver::ClickHouse {
        format!("RENAME DATABASE {quoted} TO {new_name};")
    } else {
        format!("ALTER DATABASE {quoted} RENAME TO {new_name};")
    })
}

pub fn plan_database_action(
    request: &DatabaseActionRequest,
) -> Result<String, DatabaseActionError> {
    let driver = driver(&request.driver)?;
    if request.kind != DatabaseActionKind::Create && request.name.is_empty() {
        return Err(DatabaseActionError::invalid(
            DatabaseActionField::Name,
            "This server has no other database to rename or drop.",
        ));
    }
    let quoted = name(driver, DatabaseActionField::Name, &request.name)?;
    match request.kind {
        DatabaseActionKind::Create => create_database(driver, &quoted, request),
        DatabaseActionKind::Rename => rename_database(driver, &quoted, request),
        DatabaseActionKind::Drop => {
            if request.name == request.current {
                return Err(DatabaseActionError::invalid(
                    DatabaseActionField::Name,
                    SWITCH_FIRST,
                ));
            }
            if request.confirmation != request.name {
                return Err(DatabaseActionError {
                    missing: request.confirmation.is_empty(),
                    ..DatabaseActionError::invalid(
                        DatabaseActionField::Confirmation,
                        format!("Type the database name {} to drop it.", request.name),
                    )
                });
            }
            Ok(format!("DROP DATABASE {quoted};"))
        }
    }
}

pub fn database_action_warning(
    kind: DatabaseActionKind,
    name: &str,
    connection: &str,
) -> Option<String> {
    (kind == DatabaseActionKind::Drop && !name.is_empty()).then(|| {
        format!(
            "This deletes the database {name} on {connection} with all its tables and rows. ChoscorDB cannot undo it."
        )
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseActionOutcome {
    pub title: &'static str,
    pub message: String,
}

pub fn database_action_outcome(request: &DatabaseActionRequest) -> DatabaseActionOutcome {
    let name = &request.name;
    let (title, message) = match request.kind {
        DatabaseActionKind::Create => ("Database created", format!("Created database {name}.")),
        DatabaseActionKind::Rename => (
            "Database renamed",
            format!("Renamed database {name} to {}.", request.new_name),
        ),
        DatabaseActionKind::Drop => ("Database dropped", format!("Dropped database {name}.")),
    };
    DatabaseActionOutcome { title, message }
}

pub fn database_actions_unavailable(driver_id: &str) -> Option<String> {
    driver(driver_id).err().map(|error| error.message)
}
