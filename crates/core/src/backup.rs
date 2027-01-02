use crate::actor::{ScriptBackup, ScriptRestore};
use crate::backup_archive::check_archive;
use crate::backup_machine::{BackupJob, RestoreSafety};
use choscordb_driver_api::{
    ConnectionOptions, DriverError, ErrorKind, GridEditDriver, NosqlEngine, Secret, TlsMode,
};
use choscordb_export::Cancellation;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::slice;

pub const MAX_BACKUP_OUTPUT_LINES: usize = 2_000;
const MAX_NAMED_PARTS: usize = 5;
pub const MAX_BACKUP_LINE_BYTES: usize = 4_096;
pub const BACKUP_OUTPUT_TRUNCATED: &str =
    "The output is too long. The tool continues, but ChoscorDB does not show more lines.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupDirection {
    Backup,
    Restore,
}

impl BackupDirection {
    fn noun(self) -> &'static str {
        match self {
            Self::Backup => "backup",
            Self::Restore => "restore",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackupOption {
    pub code: &'static str,
    pub label: &'static str,
    pub default: bool,
    on: &'static str,
    off: &'static str,
}

const fn option(
    code: &'static str,
    label: &'static str,
    default: bool,
    on: &'static str,
    off: &'static str,
) -> BackupOption {
    BackupOption {
        code,
        label,
        default,
        on,
        off,
    }
}

const BACKUP_FIRST: &str = "backup_first";

const KEEP_A_COPY: BackupOption = option(
    BACKUP_FIRST,
    "Back up the database before the restore",
    true,
    "",
    "",
);

const FILE_RESTORE: &[BackupOption] = &[KEEP_A_COPY];

const CUSTOM_FORMAT: &str = "custom_format";

const POSTGRES_BACKUP: &[BackupOption] = &[
    option(
        CUSTOM_FORMAT,
        "Custom archive format (needed by restore)",
        true,
        "--format=custom",
        "--format=plain",
    ),
    option("schema_only", "Schema only", false, "--schema-only", ""),
    option("data_only", "Data only", false, "--data-only", ""),
    option(
        "clean",
        "Drop objects before they are created",
        false,
        "--clean",
        "",
    ),
    option(
        "create",
        "Include the CREATE DATABASE statement",
        false,
        "--create",
        "",
    ),
    option(
        "no_owner",
        "Do not set object owners",
        false,
        "--no-owner",
        "",
    ),
];

const POSTGRES_RESTORE: &[BackupOption] = &[
    KEEP_A_COPY,
    option(
        "single_transaction",
        "Restore in one transaction",
        true,
        "--single-transaction",
        "",
    ),
    option(
        "exit_on_error",
        "Stop at the first error",
        true,
        "--exit-on-error",
        "",
    ),
    option("schema_only", "Schema only", false, "--schema-only", ""),
    option("data_only", "Data only", false, "--data-only", ""),
    option(
        "clean",
        "Drop objects before they are created",
        false,
        "--clean --if-exists",
        "",
    ),
    option(
        "no_owner",
        "Do not set object owners",
        false,
        "--no-owner",
        "",
    ),
];

const MYSQL_BACKUP: &[BackupOption] = &[
    option(
        "single_transaction",
        "Consistent snapshot (InnoDB)",
        true,
        "--single-transaction",
        "",
    ),
    option(
        "routines",
        "Include routines",
        true,
        "--routines",
        "--skip-routines",
    ),
    option(
        "triggers",
        "Include triggers",
        true,
        "--triggers",
        "--skip-triggers",
    ),
    option(
        "events",
        "Include events",
        true,
        "--events",
        "--skip-events",
    ),
    option("schema_only", "Schema only", false, "--no-data", ""),
    option("data_only", "Data only", false, "--no-create-info", ""),
    option(
        "add_drop_table",
        "Drop each table before it is created",
        true,
        "--add-drop-table",
        "--skip-add-drop-table",
    ),
];

const MYSQL_RESTORE: &[BackupOption] = &[
    KEEP_A_COPY,
    option("force", "Continue after an error", false, "--force", ""),
];

const LEAVE_OUT: &str = "leave_out";
const SAME_MOMENT: &str = "same_moment";
const TABLES_ONLY: &str = "tables_only";

const ONLY_NEW_OBJECTS: &str = "The restore only creates new objects. If the database already has one of them, the restore stops and nothing changes.";

const ONLY_NEW_KEYS: &str = "The restore only creates new keys. If the database already has one of them, the restore stops and removes the keys that it created.";

const LEAVE_PARTS_OUT: BackupOption = option(
    LEAVE_OUT,
    "Leave out the parts that ChoscorDB cannot back up",
    false,
    "",
    "",
);

const SCRIPT_BACKUP: &[BackupOption] = &[LEAVE_PARTS_OUT];

const SQL_SERVER_BACKUP: &[BackupOption] = &[
    option(
        SAME_MOMENT,
        "Read all tables at the same moment",
        true,
        "",
        "",
    ),
    LEAVE_PARTS_OUT,
];

const SCRIPT_RESTORE: &[BackupOption] = &[option(
    TABLES_ONLY,
    "Restore only the tables",
    false,
    "",
    "",
)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupFamily {
    Sqlite,
    Duckdb,
    Postgres,
    Mysql,
    Mariadb,
    Oracle,
    SqlServer,
    ClickHouse,
    Store(NosqlEngine),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScriptProduct {
    pub(crate) id: &'static str,
    pub(crate) sql: Option<GridEditDriver>,
}

impl BackupFamily {
    pub fn from_driver(driver: &str) -> Option<Self> {
        match driver {
            "sqlite" => Some(Self::Sqlite),
            "duckdb" => Some(Self::Duckdb),
            "postgres" => Some(Self::Postgres),
            "mysql" => Some(Self::Mysql),
            "mariadb" => Some(Self::Mariadb),
            "oracle" => Some(Self::Oracle),
            "sqlserver" => Some(Self::SqlServer),
            "clickhouse" => Some(Self::ClickHouse),
            other => NosqlEngine::from_id(other).map(Self::Store),
        }
    }
    pub fn options(self, direction: BackupDirection) -> &'static [BackupOption] {
        match (self, direction) {
            (Self::Sqlite | Self::Duckdb, BackupDirection::Backup) => &[],
            (Self::Sqlite | Self::Duckdb, BackupDirection::Restore) => FILE_RESTORE,
            (Self::Postgres, BackupDirection::Backup) => POSTGRES_BACKUP,
            (Self::Postgres, BackupDirection::Restore) => POSTGRES_RESTORE,
            (Self::Mysql | Self::Mariadb, BackupDirection::Backup) => MYSQL_BACKUP,
            (Self::Mysql | Self::Mariadb, BackupDirection::Restore) => MYSQL_RESTORE,
            (Self::SqlServer, BackupDirection::Backup) => SQL_SERVER_BACKUP,
            (Self::Oracle | Self::ClickHouse | Self::Store(_), BackupDirection::Backup) => {
                SCRIPT_BACKUP
            }
            (Self::Store(_), BackupDirection::Restore) => &[],
            (Self::Oracle | Self::SqlServer | Self::ClickHouse, BackupDirection::Restore) => {
                SCRIPT_RESTORE
            }
        }
    }
    pub fn notes(self, direction: BackupDirection) -> Vec<&'static str> {
        let (holds, moment) = match self {
            Self::Oracle => (
                "The file holds the objects and rows of your own schema. It does not hold users, permissions or storage settings.",
                None,
            ),
            Self::SqlServer => (
                "The file holds the objects and rows of this database. It does not hold users, permissions, storage settings or database options.",
                None,
            ),
            Self::ClickHouse => (
                "The file holds the objects and rows of this database. It does not hold users, permissions or functions.",
                Some(
                    "ClickHouse reads the tables one after another. A change during the backup can be in one table and not in another.",
                ),
            ),
            Self::Store(engine) => {
                let traits = engine.traits();
                (traits.backup_holds, Some(traits.backup_moment))
            }
            _ => return Vec::new(),
        };
        match direction {
            BackupDirection::Backup => std::iter::once(holds).chain(moment).collect(),
            BackupDirection::Restore => vec![match self {
                Self::Store(NosqlEngine::Redis | NosqlEngine::Valkey) => ONLY_NEW_KEYS,
                _ => ONLY_NEW_OBJECTS,
            }],
        }
    }
    pub fn only_adds(self) -> bool {
        self.script_product().is_some()
    }
    pub fn uses_tool(self) -> bool {
        !self.is_file() && self.script_product().is_none()
    }
    pub fn extension(self, selected: &[String]) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Duckdb => "duckdb",
            Self::Postgres if selected.iter().any(|code| code == CUSTOM_FORMAT) => "dump",
            Self::Postgres | Self::Mysql | Self::Mariadb => "sql",
            Self::Oracle | Self::SqlServer | Self::ClickHouse | Self::Store(_) => "backup",
        }
    }
    pub(crate) fn is_file(self) -> bool {
        matches!(self, Self::Sqlite | Self::Duckdb)
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Duckdb => "duckdb",
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
            Self::Mariadb => "mariadb",
            Self::Oracle => "oracle",
            Self::SqlServer => "sqlserver",
            Self::ClickHouse => "clickhouse",
            Self::Store(engine) => engine.traits().id,
        }
    }
    pub(crate) fn script_product(self) -> Option<ScriptProduct> {
        let id = self.id();
        let sql = GridEditDriver::from_id(id);
        matches!(
            self,
            Self::Oracle | Self::SqlServer | Self::ClickHouse | Self::Store(_)
        )
        .then_some(ScriptProduct { id, sql })
    }
    pub(crate) fn reads_backup_of(self, saved: Self) -> bool {
        match (self, saved) {
            (Self::Store(own), Self::Store(saved)) => own.format() == saved.format(),
            _ => self == saved,
        }
    }
    pub(crate) fn client(self) -> &'static str {
        match self {
            Self::Sqlite => "SQLite",
            Self::Duckdb => "DuckDB",
            Self::Postgres => "PostgreSQL",
            Self::Mysql => "MySQL",
            Self::Mariadb => "MariaDB",
            Self::Oracle => "Oracle",
            Self::SqlServer => "SQL Server",
            Self::ClickHouse => "ClickHouse",
            Self::Store(engine) => engine.traits().label,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BackupRequest {
    pub direction: BackupDirection,
    pub file: PathBuf,
    pub tool_folder: Option<PathBuf>,
    selected: Vec<String>,
    staged: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupField {
    File,
    ToolFolder,
}

impl BackupRequest {
    pub fn new(
        direction: BackupDirection,
        file: &str,
        tool_folder: &str,
        selected: &[String],
    ) -> Result<Self, String> {
        let request = Self::unchecked(direction, file, tool_folder, selected);
        match request.path_problem() {
            Some((_, message)) => Err(message),
            None => Ok(request),
        }
    }

    fn unchecked(
        direction: BackupDirection,
        file: &str,
        tool_folder: &str,
        selected: &[String],
    ) -> Self {
        Self {
            direction,
            file: PathBuf::from(file.trim()),
            tool_folder: Some(tool_folder.trim())
                .filter(|folder| !folder.is_empty())
                .map(PathBuf::from),
            selected: selected.to_vec(),
            staged: None,
        }
    }

    fn path_problem(&self) -> Option<(BackupField, String)> {
        let file = |message: String| Some((BackupField::File, message));
        if self.file.as_os_str().is_empty() {
            return file(format!("Choose a {} file.", self.direction.noun()));
        }
        if !self.file.is_absolute() {
            return file("Enter the full path of the file.".to_owned());
        }
        let folder = self.tool_folder.as_ref();
        folder.filter(|folder| !folder.is_absolute()).map(|_| {
            (
                BackupField::ToolFolder,
                "Enter the full path of the tool folder.".to_owned(),
            )
        })
    }

    pub fn problem(
        family: BackupFamily,
        direction: BackupDirection,
        file: &str,
        tool_folder: &str,
    ) -> Option<(BackupField, String)> {
        let request = Self::unchecked(direction, file, tool_folder, &[]);
        request.path_problem().or_else(|| {
            check_file(family, &request)
                .and_then(|()| recognise_archive(family, &request))
                .err()
                .map(|message| (BackupField::File, message))
        })
    }

    pub fn stage_in(&mut self, folder: &Path) {
        self.staged = self.file.file_name().map(|name| folder.join(name));
    }

    pub fn output(&self) -> &Path {
        self.staged.as_deref().unwrap_or(&self.file)
    }

    pub fn copy_before_restore(&self, family: BackupFamily) -> Option<Self> {
        if self.direction != BackupDirection::Restore || !self.has(BACKUP_FIRST) {
            return None;
        }
        Some(Self {
            direction: BackupDirection::Backup,
            file: free_copy_path(&self.file),
            tool_folder: self.tool_folder.clone(),
            selected: family
                .options(BackupDirection::Backup)
                .iter()
                .filter(|option| option.default)
                .map(|option| option.code.to_owned())
                .collect(),
            staged: None,
        })
    }

    pub fn job(&self, family: BackupFamily) -> BackupJob {
        if self.direction == BackupDirection::Backup {
            return BackupJob::Backup;
        }
        let safety = match family {
            BackupFamily::Sqlite | BackupFamily::Duckdb | BackupFamily::SqlServer => {
                RestoreSafety::Undone
            }
            BackupFamily::Oracle | BackupFamily::ClickHouse | BackupFamily::Store(_) => {
                RestoreSafety::Removed
            }
            BackupFamily::Postgres if self.has("single_transaction") => {
                RestoreSafety::OneTransaction
            }
            BackupFamily::Postgres | BackupFamily::Mysql | BackupFamily::Mariadb => {
                RestoreSafety::InPlace
            }
        };
        BackupJob::Restore {
            copy_first: self.has(BACKUP_FIRST),
            safety,
        }
    }

    fn has(&self, code: &str) -> bool {
        self.selected.iter().any(|selected| selected == code)
    }

    fn chosen(&self, family: BackupFamily) -> Result<Vec<BackupOption>, String> {
        let table = family.options(self.direction);
        let mut chosen = Vec::with_capacity(table.len());
        for code in &self.selected {
            let Some(found) = table.iter().find(|candidate| candidate.code == code) else {
                return Err(format!(
                    "{} has no {} option {code}.",
                    family.client(),
                    self.direction.noun()
                ));
            };
            if !chosen.contains(found) {
                chosen.push(*found);
            }
        }
        let has = |code: &str| {
            chosen
                .iter()
                .any(|option: &BackupOption| option.code == code)
        };
        if has("schema_only") && has("data_only") {
            return Err("Choose schema only or data only, not both.".to_owned());
        }
        Ok(chosen)
    }
}

fn free_copy_path(file: &Path) -> PathBuf {
    let stem = file.file_stem().unwrap_or(OsStr::new("backup"));
    let mut number = 1_u32;
    loop {
        let mut name = stem.to_owned();
        name.push(".before-restore");
        if number > 1 {
            name.push(format!("-{number}"));
        }
        if let Some(extension) = file.extension() {
            name.push(".");
            name.push(extension);
        }
        let path = file.with_file_name(name);
        if !path.exists() {
            return path;
        }
        number = number.saturating_add(1);
    }
}

fn flags(table: &[BackupOption], chosen: &[BackupOption]) -> Vec<String> {
    table
        .iter()
        .map(|option| {
            if chosen.contains(option) {
                option.on
            } else {
                option.off
            }
        })
        .flat_map(str::split_whitespace)
        .map(str::to_owned)
        .collect()
}

#[derive(Debug)]
pub struct ServerTarget {
    family: BackupFamily,
    host: String,
    port: u16,
    database: String,
    user: String,
    password: Option<Secret>,
    tls: TlsMode,
    root_certificate: Option<PathBuf>,
}

impl Clone for ServerTarget {
    fn clone(&self) -> Self {
        Self {
            family: self.family,
            host: self.host.clone(),
            port: self.port,
            database: self.database.clone(),
            user: self.user.clone(),
            password: self
                .password
                .as_ref()
                .map(|secret| Secret::new(secret.expose())),
            tls: self.tls.clone(),
            root_certificate: self.root_certificate.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum BackupTarget {
    File(BackupFamily),
    Server(Box<ServerTarget>),
    Unavailable(&'static str),
}

const NO_TUNNEL: &str =
    "Backup and restore cannot use an SSH tunnel. The client tools connect to the server directly.";
const NO_CLIENT_CERTIFICATE: &str = "Backup and restore cannot use a client certificate.";
const NO_PROXY: &str =
    "Backup and restore cannot use a SOCKS proxy. The client tools connect to the server directly.";

fn client_tools_blocked(
    tunnel: bool,
    proxy: bool,
    client_certificate: bool,
) -> Option<&'static str> {
    [
        (tunnel, NO_TUNNEL),
        (proxy, NO_PROXY),
        (client_certificate, NO_CLIENT_CERTIFICATE),
    ]
    .into_iter()
    .find_map(|(used, reason)| used.then_some(reason))
}

impl BackupTarget {
    pub fn family(&self) -> Option<BackupFamily> {
        match self {
            Self::File(family) => Some(*family),
            Self::Server(server) => Some(server.family),
            Self::Unavailable(_) => None,
        }
    }

    pub fn from_options(options: &ConnectionOptions) -> Self {
        let (
            family,
            proxy,
            host,
            port,
            database,
            user,
            password,
            tls,
            root_certificate,
            tls_identity,
            ssh,
        ) = match options {
            ConnectionOptions::Sqlite { .. } => return Self::File(BackupFamily::Sqlite),
            ConnectionOptions::Duckdb { .. } => return Self::File(BackupFamily::Duckdb),
            ConnectionOptions::Oracle { .. } => return Self::File(BackupFamily::Oracle),
            ConnectionOptions::SqlServer { .. } => return Self::File(BackupFamily::SqlServer),
            ConnectionOptions::ClickHouse { .. } => return Self::File(BackupFamily::ClickHouse),
            ConnectionOptions::Nosql { engine, .. } => {
                return Self::File(BackupFamily::Store(*engine));
            }
            ConnectionOptions::Postgres {
                proxy,
                host,
                port,
                database,
                user,
                password,
                tls,
                root_certificate,
                tls_identity,
                ssh,
                ..
            } => (
                BackupFamily::Postgres,
                proxy,
                host,
                port,
                database,
                user,
                password,
                tls,
                root_certificate,
                tls_identity,
                ssh,
            ),
            ConnectionOptions::Mysql {
                proxy,
                host,
                port,
                database,
                user,
                password,
                tls,
                root_certificate,
                tls_identity,
                ssh,
                ..
            } => (
                BackupFamily::Mysql,
                proxy,
                host,
                port,
                database,
                user,
                password,
                tls,
                root_certificate,
                tls_identity,
                ssh,
            ),
            ConnectionOptions::Mariadb {
                proxy,
                host,
                port,
                database,
                user,
                password,
                tls,
                root_certificate,
                tls_identity,
                ssh,
                ..
            } => (
                BackupFamily::Mariadb,
                proxy,
                host,
                port,
                database,
                user,
                password,
                tls,
                root_certificate,
                tls_identity,
                ssh,
            ),
        };
        let blocked = client_tools_blocked(ssh.is_some(), proxy.is_some(), tls_identity.is_some());
        if let Some(reason) = blocked {
            return Self::Unavailable(reason);
        }
        Self::Server(Box::new(ServerTarget {
            family,
            host: host.clone(),
            port: *port,
            database: database.clone(),
            user: user.clone(),
            password: password.as_ref().map(|secret| Secret::new(secret.expose())),
            tls: tls.clone(),
            root_certificate: root_certificate.clone(),
        }))
    }
}

#[derive(Debug)]
pub struct ToolCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(&'static str, String)>,
    pub password_env: &'static str,
    pub password: Option<Secret>,
    pub stdin: Option<PathBuf>,
    pub error_prefix: Option<&'static str>,
}

impl ToolCommand {
    pub fn preview(&self) -> String {
        let mut parts = Vec::with_capacity(self.args.len() + 3);
        if self.password.is_some() {
            parts.push(format!("{}=<hidden>", self.password_env));
        }
        parts.push(shell_word(&self.program.to_string_lossy()));
        parts.extend(self.args.iter().map(|arg| shell_word(arg)));
        if let Some(stdin) = &self.stdin {
            parts.push(format!("< {}", shell_word(&stdin.to_string_lossy())));
        }
        format!("$ {}", parts.join(" "))
    }
    pub fn reports_error(&self, line: &str) -> bool {
        self.error_prefix
            .is_some_and(|prefix| line.starts_with(prefix))
    }
    pub fn failure_cause<'a>(&self, line: &'a str) -> Option<&'a str> {
        if self.reports_error(line) {
            return Some(line.trim());
        }
        let said = line.trim().strip_prefix(&self.name())?.strip_prefix(':')?;
        let said = said.trim_start();
        ["error: ", "fatal: ", "Error: ", "Got error: "]
            .into_iter()
            .find_map(|label| said.strip_prefix(label))
    }
    pub fn failure_detail<'a>(&self, line: &'a str) -> Option<&'a str> {
        let said = line.trim().strip_prefix(&self.name())?;
        said.strip_prefix(": detail: ")
    }
    pub fn name(&self) -> String {
        self.program
            .file_stem()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }
}

pub fn backup_next_step(failure: &str) -> Option<&'static str> {
    [
        (
            "server version mismatch",
            "Choose a tool folder with client tools that are as new as the server.",
        ),
        (
            "already exists",
            "Turn on “Drop objects before they are created” to replace the objects.",
        ),
    ]
    .into_iter()
    .find(|(marker, _)| failure.starts_with("pg_") && failure.contains(marker))
    .map(|(_, step)| step)
}

fn shell_word(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_=./:,@+".contains(c))
    {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[derive(Debug)]
pub enum BackupPlan {
    SqliteVacuum { sql: String },
    DriverCopy { file: PathBuf },
    DriverRestore { file: PathBuf },
    Script(ScriptBackup),
    ScriptRestore(ScriptRestore),
    Tool(ToolCommand),
}

pub fn plan_backup(
    target: &BackupTarget,
    request: &BackupRequest,
    folders: &[PathBuf],
) -> Result<BackupPlan, DriverError> {
    let invalid = |message: String| DriverError::new(ErrorKind::InvalidInput, message);
    match target {
        BackupTarget::Unavailable(reason) => Err(DriverError::new(ErrorKind::Unsupported, *reason)),
        BackupTarget::File(family) => plan_file(*family, request).map_err(invalid),
        BackupTarget::Server(server) => plan_server(server, request, folders).map_err(invalid),
    }
}

fn plan_server(
    server: &ServerTarget,
    request: &BackupRequest,
    folders: &[PathBuf],
) -> Result<BackupPlan, String> {
    let chosen = request.chosen(server.family)?;
    check_file(server.family, request)?;
    let program = find_tool(server.family, request, folders)?;
    Ok(BackupPlan::Tool(match server.family {
        BackupFamily::Postgres => postgres_command(server, request, &chosen, program)?,
        _ => mysql_command(server, request, &chosen, program)?,
    }))
}

fn plan_file(family: BackupFamily, request: &BackupRequest) -> Result<BackupPlan, String> {
    request.chosen(family)?;
    check_file(family, request)?;
    if family.script_product().is_some() {
        return Ok(plan_script(request));
    }
    if request.direction == BackupDirection::Restore {
        return Ok(BackupPlan::DriverRestore {
            file: request.file.clone(),
        });
    }
    if family == BackupFamily::Duckdb {
        return Ok(BackupPlan::DriverCopy {
            file: request.output().to_path_buf(),
        });
    }
    let path = request
        .output()
        .to_str()
        .ok_or("The backup path must be UTF-8 text.")?;
    Ok(BackupPlan::SqliteVacuum {
        sql: format!("VACUUM INTO '{}'", path.replace('\'', "''")),
    })
}

fn plan_script(request: &BackupRequest) -> BackupPlan {
    match request.direction {
        BackupDirection::Backup => BackupPlan::Script(ScriptBackup {
            file: request.output().to_path_buf(),
            leave_out: request.has(LEAVE_OUT),
            same_moment: request.has(SAME_MOMENT),
        }),
        BackupDirection::Restore => BackupPlan::ScriptRestore(ScriptRestore {
            file: request.file.clone(),
            tables_only: request.has(TABLES_ONLY),
        }),
    }
}

fn recognise_archive(family: BackupFamily, request: &BackupRequest) -> Result<(), String> {
    if request.direction == BackupDirection::Backup || family.script_product().is_none() {
        return Ok(());
    }
    crate::backup_archive::ArchiveReader::open(&request.file).map(drop)
}

fn check_file(family: BackupFamily, request: &BackupRequest) -> Result<(), String> {
    match request.direction {
        BackupDirection::Backup if family.is_file() && request.file.exists() => Err(format!(
            "Choose a new file. {} cannot back up into an existing file.",
            family.client()
        )),
        BackupDirection::Backup => match request.file.parent() {
            Some(folder) if folder.is_dir() => Ok(()),
            _ => Err(format!(
                "The folder of {} does not exist.",
                request.file.display()
            )),
        },
        BackupDirection::Restore if request.file.is_file() => Ok(()),
        BackupDirection::Restore => Err(format!("{} is not a file.", request.file.display())),
    }
}

fn tool_name(family: BackupFamily, direction: BackupDirection) -> &'static str {
    match (family, direction) {
        (
            BackupFamily::Sqlite
            | BackupFamily::Duckdb
            | BackupFamily::Oracle
            | BackupFamily::SqlServer
            | BackupFamily::ClickHouse
            | BackupFamily::Store(_),
            _,
        ) => "The client tool",
        (BackupFamily::Postgres, BackupDirection::Backup) => "pg_dump",
        (BackupFamily::Postgres, BackupDirection::Restore) => "pg_restore",
        (BackupFamily::Mysql, BackupDirection::Backup) => "mysqldump",
        (BackupFamily::Mysql, BackupDirection::Restore) => "mysql",
        (BackupFamily::Mariadb, BackupDirection::Backup) => "mariadb-dump",
        (BackupFamily::Mariadb, BackupDirection::Restore) => "mariadb",
    }
}

fn find_tool(
    family: BackupFamily,
    request: &BackupRequest,
    folders: &[PathBuf],
) -> Result<PathBuf, String> {
    let name = tool_name(family, request.direction);
    let folders = request
        .tool_folder
        .as_ref()
        .map_or(folders, slice::from_ref);
    let file = OsString::from(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let found = folders
        .iter()
        .map(|folder| folder.join(&file))
        .find(|candidate| candidate.is_file());
    if let Some(found) = found {
        return Ok(found);
    }
    let client = family.client();
    Err(match &request.tool_folder {
        Some(folder) => format!(
            "{name} is not in {}. Choose the folder that contains the {client} client tools.",
            folder.display()
        ),
        None => format!(
            "{name} was not found. Install the {client} client tools, or choose the folder that contains them."
        ),
    })
}

fn database(server: &ServerTarget) -> Result<String, String> {
    match server.database.as_str() {
        "" => Err("Enter a database in the connection.".to_owned()),
        name if name.starts_with('-') => {
            Err("The database name cannot start with a hyphen.".to_owned())
        }
        name if name.contains('\0') => {
            Err("The database name cannot contain a NUL character.".to_owned())
        }
        name => Ok(name.to_owned()),
    }
}

fn postgres_command(
    server: &ServerTarget,
    request: &BackupRequest,
    chosen: &[BackupOption],
    program: PathBuf,
) -> Result<ToolCommand, String> {
    let database = database(server)?;
    let mut args = vec![
        format!("--host={}", server.host),
        format!("--port={}", server.port),
        format!("--username={}", server.user),
        format!(
            "--dbname=dbname='{}'",
            database.replace('\\', "\\\\").replace('\'', "\\'")
        ),
        "--no-password".to_owned(),
        "--verbose".to_owned(),
    ];
    match request.direction {
        BackupDirection::Backup => {
            args.extend(flags(POSTGRES_BACKUP, chosen));
            args.push(format!("--file={}", path_text(request.output())?));
        }
        BackupDirection::Restore => {
            if !postgres_archive(&request.file)? {
                return Err("pg_restore needs a custom or tar archive. Run a plain SQL backup with Run SQL file.".to_owned());
            }
            args.extend(flags(POSTGRES_RESTORE, chosen));
            args.push(path_text(&request.file)?);
        }
    }
    let mut env = vec![(
        "PGSSLMODE",
        match server.tls {
            TlsMode::Disable => "disable",
            TlsMode::Prefer => "prefer",
            TlsMode::Require => "require",
            TlsMode::VerifyCa => "verify-ca",
            TlsMode::VerifyFull => "verify-full",
        }
        .to_owned(),
    )];
    if let Some(certificate) = &server.root_certificate {
        env.push(("PGSSLROOTCERT", path_text(certificate)?));
    }
    Ok(ToolCommand {
        program,
        args,
        env,
        password_env: "PGPASSWORD",
        password: password(server),
        stdin: None,
        error_prefix: None,
    })
}

const INCOMPLETE_DUMP: &str = "The backup file is incomplete, because its end is missing. No statement ran. Choose a complete backup file.";
const DUMP_EDGE_BYTES: u64 = 4_096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DumpEnd {
    Present,
    Missing,
    NotMarked,
}

fn file_edges(file: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
    use std::io::{Read, Seek, SeekFrom};
    let read = || -> std::io::Result<(Vec<u8>, Vec<u8>)> {
        let mut source = std::fs::File::open(file)?;
        let size = source.metadata()?.len();
        let (mut head, mut tail) = (Vec::new(), Vec::new());
        (&mut source).take(DUMP_EDGE_BYTES).read_to_end(&mut head)?;
        source.seek(SeekFrom::Start(size.saturating_sub(DUMP_EDGE_BYTES)))?;
        source.take(DUMP_EDGE_BYTES).read_to_end(&mut tail)?;
        Ok((head, tail))
    };
    read().map_err(|error| format!("{} cannot be read: {error}", file.display()))
}

fn contains(bytes: &[u8], text: &str) -> bool {
    bytes
        .windows(text.len())
        .any(|window| window == text.as_bytes())
}

fn mysql_dump(file: &Path) -> Result<DumpEnd, String> {
    let (head, tail) = file_edges(file)?;
    let marked = contains(&head, "-- MySQL dump ") || contains(&head, "-- MariaDB dump ");
    Ok(match (contains(&tail, "-- Dump completed"), marked) {
        (true, _) => DumpEnd::Present,
        (false, true) => DumpEnd::Missing,
        (false, false) => DumpEnd::NotMarked,
    })
}

pub fn check_written_backup(family: BackupFamily, file: &Path) -> Result<(), String> {
    if family.script_product().is_some() {
        return check_archive(file, &Cancellation::default()).map(|_| ());
    }
    let (head, tail) = file_edges(file)?;
    let complete = match family {
        BackupFamily::Oracle
        | BackupFamily::SqlServer
        | BackupFamily::ClickHouse
        | BackupFamily::Store(_) => false,
        BackupFamily::Sqlite | BackupFamily::Duckdb => !head.is_empty(),
        BackupFamily::Postgres => {
            head.starts_with(b"PGDMP") || contains(&tail, "-- PostgreSQL database dump complete")
        }
        BackupFamily::Mysql | BackupFamily::Mariadb => contains(&tail, "-- Dump completed"),
    };
    if complete {
        Ok(())
    } else {
        Err("The client tool ended without an error, but the backup is incomplete.".to_owned())
    }
}

fn postgres_archive(file: &Path) -> Result<bool, String> {
    use std::io::Read;
    let mut header = Vec::with_capacity(262);
    std::fs::File::open(file)
        .and_then(|file| file.take(262).read_to_end(&mut header))
        .map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
    Ok(header.starts_with(b"PGDMP") || header.get(257..262) == Some(b"ustar".as_slice()))
}

fn mysql_command(
    server: &ServerTarget,
    request: &BackupRequest,
    chosen: &[BackupOption],
    program: PathBuf,
) -> Result<ToolCommand, String> {
    let database = database(server)?;
    let mut args = vec![
        format!("--host={}", server.host),
        format!("--port={}", server.port),
        "--protocol=TCP".to_owned(),
        format!("--user={}", server.user),
    ];
    args.extend(mysql_tls(server)?);
    let stdin = match request.direction {
        BackupDirection::Backup => {
            args.push("--verbose".to_owned());
            args.push("--comments".to_owned());
            if server.family == BackupFamily::Mysql {
                args.push("--loose-set-gtid-purged=OFF".to_owned());
            }
            args.extend(flags(MYSQL_BACKUP, chosen));
            args.push(format!("--result-file={}", path_text(request.output())?));
            args.push(database);
            None
        }
        BackupDirection::Restore => {
            if mysql_dump(&request.file)? == DumpEnd::Missing {
                return Err(INCOMPLETE_DUMP.to_owned());
            }
            args.push("--binary-mode".to_owned());
            args.push(format!("--database={database}"));
            args.extend(flags(MYSQL_RESTORE, chosen));
            Some(request.file.clone())
        }
    };
    Ok(ToolCommand {
        program,
        args,
        env: Vec::new(),
        password_env: "MYSQL_PWD",
        password: password(server),
        stdin,
        error_prefix: (request.direction == BackupDirection::Restore).then_some("ERROR "),
    })
}

fn mysql_tls(server: &ServerTarget) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = match (server.family, &server.tls) {
        (_, TlsMode::Prefer) => Vec::new(),
        (BackupFamily::Mariadb, TlsMode::Disable) => vec!["--skip-ssl".into()],
        (BackupFamily::Mariadb, TlsMode::Require) => vec!["--ssl".into()],
        (BackupFamily::Mariadb, TlsMode::VerifyCa | TlsMode::VerifyFull) => {
            vec!["--ssl".into(), "--ssl-verify-server-cert".into()]
        }
        (_, TlsMode::Disable) => vec!["--ssl-mode=DISABLED".into()],
        (_, TlsMode::Require) => vec!["--ssl-mode=REQUIRED".into()],
        (_, TlsMode::VerifyCa) => vec!["--ssl-mode=VERIFY_CA".into()],
        (_, TlsMode::VerifyFull) => vec!["--ssl-mode=VERIFY_IDENTITY".into()],
    };
    if let Some(certificate) = &server.root_certificate {
        args.push(format!("--ssl-ca={}", path_text(certificate)?));
    }
    Ok(args)
}

fn password(server: &ServerTarget) -> Option<Secret> {
    server
        .password
        .as_ref()
        .map(|secret| Secret::new(secret.expose()))
}

fn path_text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{} must be UTF-8 text.", path.display()))
}

pub fn backup_output_line(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let text = String::from_utf8_lossy(&line[..line.len().min(MAX_BACKUP_LINE_BYTES)]);
    text.into_owned()
}

pub fn kept_copy(file: &Path) -> String {
    format!("The database before the restore is in {}.", file.display())
}

pub fn saved_as(file: &Path) -> String {
    format!("Saved the backup as {}.", file.display())
}

pub fn saved_without(left_out: &[String]) -> String {
    let named = left_out.iter().take(MAX_NAMED_PARTS);
    let named: Vec<&str> = named.map(String::as_str).collect();
    let more = match left_out.len().saturating_sub(MAX_NAMED_PARTS) {
        0 => String::new(),
        count => format!("; and {count} more"),
    };
    format!(
        "The backup is complete, but it does not have these parts: {}{more}.",
        named.join("; ")
    )
}

pub fn restored_with_copy(file: &Path) -> String {
    format!(
        "The database now has the data of the backup. {}",
        kept_copy(file)
    )
}
