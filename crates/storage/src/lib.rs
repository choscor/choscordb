mod appearance;
mod assistant;
mod metadata_cache;
mod preferences;
mod profile_folders;
mod query_preferences;
pub use assistant::{AssistantAccess, AssistantPreferences};
mod result_columns;
mod workspace_update;
pub use appearance::{
    APPEARANCE_LAYOUT_VERSION, AppearanceLayout, MAX_APPEARANCE_LAYOUT_BYTES,
    MAX_RESULT_COLUMN_NAME_BYTES, MAX_RESULT_COLUMN_WIDTHS, MAX_SCREEN_NAME_BYTES,
    MAX_WINDOW_DIMENSION, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, ResultColumnWidth, SidebarTab,
    ThemeMode, WindowGeometry, WorkspaceLayout,
};
use choscordb_driver_api::{ConnectionOptions, DISK_FULL, DISK_NOT_SAVED, Secret, disk_failure};
pub use choscordb_driver_api::{OracleService, SshTunnel, TlsMode};
use choscordb_sqlite_counters::quiet;
pub use metadata_cache::{CachedChild, METADATA_CACHE_SECONDS};
pub use preferences::{
    DEFAULT_EDITOR_FONT_SIZE, DEFAULT_FORMAT_INDENT, EDITOR_PREFERENCES_VERSION, EditorPreferences,
    MAX_EDITOR_FONT_SIZE, MAX_FONT_FAMILY_BYTES, MAX_FORMAT_INDENT, MAX_SHORTCUT_SEQUENCE_BYTES,
    MIN_EDITOR_FONT_SIZE, MIN_FORMAT_INDENT, ShortcutCommand, ShortcutDefault, ShortcutOverride,
    displaced_shortcut_defaults, shortcut_blocks_typing,
};
pub use profile_folders::{
    MAX_PROFILE_FOLDER_NAME_BYTES, MAX_PROFILE_FOLDERS, ProfileFolder, profile_folder_name_error,
};
pub use query_preferences::{
    DEFAULT_CONNECTION_TIMEOUT_SECONDS, DEFAULT_STOP_ON_FIRST_ERROR,
    MAX_CONNECTION_TIMEOUT_SECONDS, MAX_QUERY_TIMEOUT_SECONDS, MIN_CONNECTION_TIMEOUT_SECONDS,
    QUERY_PREFERENCES_VERSION, QueryPreferences,
};
pub use result_columns::{
    ColumnLayoutError, MAX_HIDDEN_COLUMN_CONTEXT_BYTES, MAX_HIDDEN_COLUMN_CONTEXTS,
    MAX_HIDDEN_COLUMN_NAME_BYTES, MAX_HIDDEN_COLUMNS, result_columns_context, toggle_hidden_column,
    validate_hidden_result_columns,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;
pub use workspace_update::{WorkspaceTabUpdate, WorkspaceUpdate, validate_workspace_update};

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("invalid editor preferences")]
    InvalidPreferences,
    #[error("invalid query preferences")]
    InvalidQueryPreferences,
    #[error("invalid appearance or layout preferences")]
    InvalidAppearance,
    #[error("stored appearance or layout preferences are corrupt")]
    CorruptAppearance,
    #[error("stored appearance or layout version {0} is unsupported")]
    UnsupportedAppearanceVersion(u64),
    #[error("local database operation failed: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("local database file cannot be made private: {0}")]
    PrivateFile(#[source] std::io::Error),
    #[error("stored data encoding is invalid: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("profile does not exist")]
    ProfileMissing,
    #[error("folder does not exist")]
    FolderMissing,
    #[error("{0}")]
    InvalidFolder(String),
    #[error("invalid connection profile")]
    InvalidProfile,
    #[error("local metadata resource limit exceeded")]
    ResourceLimit,
    #[error("this setting must be changed through its dedicated API")]
    ReservedSetting,
    #[error("invalid hidden result columns")]
    InvalidColumnLayout,
    #[error("invalid editor recovery or history data")]
    InvalidDocument,
    #[error("the saved text of a SQL tab is missing")]
    DocumentMissing,
    #[error("invalid history retention policy")]
    InvalidRetention,
    #[error("saved history changed while searching; retry the search")]
    StaleHistoryCursor,
    #[error("local database schema is newer than this application")]
    NewerSchema,
}
pub type Result<T> = std::result::Result<T, StorageError>;
impl StorageError {
    pub fn cause(&self) -> Option<String> {
        use rusqlite::ErrorCode;
        let cause = match self {
            Self::PrivateFile(error) => return Some(disk_failure(error)),
            Self::NewerSchema => {
                "A newer version of ChoscorDB saved this data. Update ChoscorDB to open it."
            }
            Self::Database(error) => match error.sqlite_error_code()? {
                ErrorCode::DiskFull => DISK_FULL,
                ErrorCode::SystemIoFailure => DISK_NOT_SAVED,
                ErrorCode::ReadOnly | ErrorCode::CannotOpen | ErrorCode::PermissionDenied => {
                    "ChoscorDB cannot write to its data folder. Check the permissions of the folder, then try again."
                }
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => {
                    "Another ChoscorDB window uses the data file. Try again."
                }
                ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => {
                    "The ChoscorDB data file is damaged."
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(cause.into())
    }
    pub(crate) fn is_unwritable(&self) -> bool {
        use rusqlite::ErrorCode;
        matches!(self, Self::Database(error) if matches!(
            error.sqlite_error_code(),
            Some(ErrorCode::DiskFull | ErrorCode::SystemIoFailure | ErrorCode::ReadOnly)
        ))
    }
    pub fn describe(&self, action: &str) -> String {
        match self.cause() {
            Some(cause) => format!("{action} {cause}"),
            None => action.into(),
        }
    }
}

#[cfg(unix)]
fn make_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let mode = std::fs::metadata(path)?.permissions().mode();
    if mode & 0o077 != 0 {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o700))?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub group_id: Option<String>,
    pub configuration: ProfileConfiguration,
    pub credential_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_credential_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_private_key_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_credential_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_credential_ref: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ssh_jump_credential_refs: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ssh_jump_private_key_refs: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub environment: ConnectionEnvironment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_label: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color: ConnectionColor,
    #[serde(default, skip_serializing_if = "is_default")]
    pub safety: SafetyLevel,
    #[serde(default, skip_serializing_if = "is_default")]
    pub row_limit: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub assistant: AssistantAccess,
}

impl ConnectionProfile {
    fn single_credentials(&mut self) -> [&mut Option<String>; 5] {
        [
            &mut self.credential_ref,
            &mut self.ssh_credential_ref,
            &mut self.ssh_private_key_ref,
            &mut self.tls_credential_ref,
            &mut self.proxy_credential_ref,
        ]
    }

    pub fn credential_references(&self) -> Vec<String> {
        [
            &self.credential_ref,
            &self.ssh_credential_ref,
            &self.ssh_private_key_ref,
            &self.tls_credential_ref,
            &self.proxy_credential_ref,
        ]
        .into_iter()
        .flatten()
        .chain(self.ssh_jump_credential_refs.values())
        .chain(self.ssh_jump_private_key_refs.values())
        .cloned()
        .collect()
    }

    pub fn forget_credential(&mut self, reference: &str) {
        for single in self.single_credentials() {
            single.take_if(|held| held == reference);
        }
        self.ssh_jump_credential_refs
            .retain(|_, held| held != reference);
        self.ssh_jump_private_key_refs
            .retain(|_, held| held != reference);
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

pub const MAX_ENVIRONMENT_LABEL_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionEnvironment {
    #[default]
    None,
    Local,
    Development,
    Testing,
    Staging,
    Production,
    Custom,
}

impl ConnectionEnvironment {
    pub fn code(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Local => "local",
            Self::Development => "development",
            Self::Testing => "testing",
            Self::Staging => "staging",
            Self::Production => "production",
            Self::Custom => "custom",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.code() == code)
    }
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Local,
        Self::Development,
        Self::Testing,
        Self::Staging,
        Self::Production,
        Self::Custom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Local => "Local",
            Self::Development => "Development",
            Self::Testing => "Testing",
            Self::Staging => "Staging",
            Self::Production => "Production",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionColor {
    #[default]
    Automatic,
    Neutral,
    Blue,
    Green,
    Orange,
    Red,
}

impl ConnectionColor {
    pub fn code(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Neutral => "neutral",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Red => "red",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.code() == code)
    }
    pub const ALL: [Self; 6] = [
        Self::Automatic,
        Self::Neutral,
        Self::Blue,
        Self::Green,
        Self::Orange,
        Self::Red,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Neutral => "Gray",
            Self::Blue => "Blue",
            Self::Green => "Green",
            Self::Orange => "Orange",
            Self::Red => "Red",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionTone {
    Neutral,
    Brand,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyLevel {
    Silent,
    #[default]
    ConfirmWrites,
    ConfirmAll,
    ReadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionGate {
    Run,
    Confirm,
    Reject,
}
impl SafetyLevel {
    pub fn gate(self, reads_only: bool, destructive: bool) -> ExecutionGate {
        match self {
            Self::Silent => ExecutionGate::Run,
            Self::ConfirmWrites if destructive => ExecutionGate::Confirm,
            Self::ConfirmWrites => ExecutionGate::Run,
            Self::ConfirmAll => ExecutionGate::Confirm,
            Self::ReadOnly if reads_only => ExecutionGate::Run,
            Self::ReadOnly => ExecutionGate::Reject,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::Silent => "silent",
            Self::ConfirmWrites => "confirm_writes",
            Self::ConfirmAll => "confirm_all",
            Self::ReadOnly => "read_only",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.code() == code)
    }
    pub const ALL: [Self; 4] = [
        Self::Silent,
        Self::ConfirmWrites,
        Self::ConfirmAll,
        Self::ReadOnly,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Silent => "Run without confirmation",
            Self::ConfirmWrites => "Confirm destructive statements",
            Self::ConfirmAll => "Confirm each statement",
            Self::ReadOnly => "Read-only",
        }
    }
    pub fn session_unavailable(self) -> Option<&'static str> {
        (self == Self::ReadOnly).then_some(
            "Edit the connection to set Read-only. The connection then rejects all writes.",
        )
    }
    pub fn locks_session(self) -> bool {
        self == Self::ReadOnly
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Silent => "Silent",
            Self::ConfirmWrites => "Confirm destructive",
            Self::ConfirmAll => "Confirm all",
            Self::ReadOnly => "Read-only",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "driver", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileConfiguration {
    Sqlite {
        path: String,
        read_only: bool,
    },
    Duckdb {
        path: String,
        read_only: bool,
    },
    Mysql {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        database: String,
        user: String,
        tls: PostgresTls,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
    Mariadb {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        database: String,
        user: String,
        tls: PostgresTls,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
    Oracle {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        service: OracleService,
        user: String,
        tls: TlsMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
    #[serde(rename = "sqlserver")]
    SqlServer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        database: String,
        user: String,
        tls: TlsMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
    #[serde(rename = "clickhouse")]
    ClickHouse {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        database: String,
        user: String,
        tls: PostgresTls,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
    Nosql {
        engine: choscordb_driver_api::NosqlEngine,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        database: String,
        user: String,
        tls: PostgresTls,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
    Postgres {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<choscordb_driver_api::SocksProxy>,
        host: String,
        port: u16,
        database: String,
        user: String,
        tls: PostgresTls,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh: Option<SshTunnel>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostgresTls {
    pub mode: TlsMode,
    pub root_certificate_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_identity_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_key_path: Option<String>,
}

impl PostgresTls {
    fn identity(&self) -> Option<choscordb_driver_api::TlsIdentity> {
        let path = self.client_identity_path.as_ref()?;
        Some(choscordb_driver_api::TlsIdentity {
            path: path.into(),
            key_path: self.client_key_path.as_ref().map(Into::into),
            password: None,
        })
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorDocument {
    pub id: String,
    pub title: String,
    pub sql: String,
    pub profile_id: Option<String>,
    pub file_path: Option<String>,
    pub cursor_offset: u64,
    pub selection_anchor: u64,
    pub modified: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectTab {
    pub profile_id: String,
    pub object_type: String,
    pub object_id: String,
    pub label: String,
    pub pane: u32,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum WorkspaceTab {
    Sql(EditorDocument),
    Object(ObjectTab),
}
#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceSnapshot {
    pub tabs: Vec<WorkspaceTab>,
    pub active_index: usize,
}
impl std::fmt::Debug for WorkspaceTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WorkspaceTab([REDACTED])")
    }
}
impl std::fmt::Debug for WorkspaceSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WorkspaceSnapshot([REDACTED])")
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    Completed,
    Failed,
    Cancelled,
    Disconnected,
}
impl HistoryStatus {
    pub const ALL: [Self; 4] = [
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
        Self::Disconnected,
    ];
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Disconnected => "disconnected",
        }
    }
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::Disconnected => "Disconnected",
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryEntry {
    pub id: String,
    pub profile_id: Option<String>,
    pub sql: String,
    pub timestamp: i64,
    pub duration_ms: u64,
    pub status: HistoryStatus,
    pub row_count: Option<u64>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub assistant: bool,
}
pub struct HistorySearchResult {
    pub entries: Vec<HistoryEntry>,
    pub incomplete: bool,
    pub next_offset: u64,
}
pub const MAX_HISTORY_SEARCH_RESULTS: u32 = 100;
pub const MAX_HISTORY_SEARCH_QUERY_BYTES: usize = 1024;
pub fn validate_history_search(query: &str, limit: u32, offset: u64) -> Result<()> {
    if limit == 0
        || limit > MAX_HISTORY_SEARCH_RESULTS
        || query.len() > MAX_HISTORY_SEARCH_QUERY_BYTES
        || offset > i64::MAX as u64
    {
        return Err(StorageError::ResourceLimit);
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryPolicy {
    pub enabled: bool,
    pub max_age_days: u32,
    pub max_records: u32,
}
impl Default for HistoryPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            max_age_days: 90,
            max_records: 10_000,
        }
    }
}

const USER_AFTER_RETIRED_PASSWORD_FILE: &str = "postgres";
const MARIADB_PROFILES_SCHEMA: i64 = 4;
const ORACLE_PROFILES_SCHEMA: i64 = 5;
const SQL_SERVER_PROFILES_SCHEMA: i64 = 6;
const DUCKDB_PROFILES_SCHEMA: i64 = 7;
const CLICKHOUSE_PROFILES_SCHEMA: i64 = 8;
const NOSQL_PROFILES_SCHEMA: i64 = 9;

pub struct Storage {
    db: Connection,
}
impl Storage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        #[cfg(unix)]
        make_private(path.as_ref()).map_err(StorageError::PrivateFile)?;
        Self::initialize(quiet(Connection::open(path)?)?)
    }
    pub fn in_memory() -> Result<Self> {
        Self::initialize(quiet(Connection::open_in_memory()?)?)
    }
    fn initialize(mut db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY);",
        )?;
        let version: i64 = tx.query_row(
            "SELECT coalesce(max(version),0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?;
        if version > NOSQL_PROFILES_SCHEMA {
            return Err(StorageError::NewerSchema);
        }
        if version == 0 {
            tx.execute_batch(include_str!("schema.sql"))?;
            tx.execute("INSERT INTO schema_migrations(version) VALUES (1)", [])?;
        }
        if version < 2 {
            tx.execute_batch(
                "CREATE TABLE pending_credential_cleanup(reference TEXT PRIMARY KEY NOT NULL);",
            )?;
            tx.execute("INSERT INTO schema_migrations(version) VALUES (2)", [])?;
        }
        if version < 3 {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS appearance_layout(\
                    singleton INTEGER PRIMARY KEY NOT NULL CHECK(singleton=1),\
                    value TEXT NOT NULL\
                );",
            )?;
            tx.execute("INSERT INTO schema_migrations(version) VALUES (3)", [])?;
        }
        tx.commit()?;
        let mut store = Self { db };
        match store.history_policy() {
            Ok(policy) => match store.prune_history_by(&policy, unix_now()) {
                Err(error) if error.is_unwritable() => {}
                result => result?,
            },
            Err(
                StorageError::Encoding(_)
                | StorageError::InvalidDocument
                | StorageError::InvalidRetention
                | StorageError::ResourceLimit,
            ) => {}
            Err(error) => return Err(error),
        }
        Ok(store)
    }
    pub fn save_profile(&mut self, profile: &ConnectionProfile) -> Result<()> {
        let data = encode_profile(profile)?;
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let previous = credential_references(&tx, &profile.id)?;
        let saved = tx
            .query_row(
                "SELECT id, data FROM connection_profiles WHERE id=?1",
                [&profile.id],
                |row| Ok(decode_profile(row)),
            )
            .optional()?
            .transpose()?;
        match &saved {
            None => check_profile_capacity(&tx)?,
            Some(saved) if saved.configuration != profile.configuration => {
                tx.execute(
                    "DELETE FROM metadata_cache WHERE profile_id=?1",
                    [&profile.id],
                )?;
            }
            Some(_) => {}
        }
        tx.execute("INSERT INTO connection_profiles(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![profile.id, data])?;
        if let Some(version) = profile.configuration.required_schema() {
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations(version) VALUES (?1)",
                [version],
            )?;
        }
        let kept = profile.credential_references();
        for reference in previous
            .into_iter()
            .filter(|reference| !kept.contains(reference))
        {
            enqueue_cleanup(&tx, &reference)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn profile(&self, id: &str) -> Result<Option<ConnectionProfile>> {
        validate_field(id, 256)?;
        let mut stmt = self
            .db
            .prepare("SELECT id, data FROM connection_profiles WHERE id=?1")?;
        let mut rows = stmt.query([id])?;
        rows.next()?.map(decode_profile).transpose()
    }
    pub fn profiles(&self) -> Result<Vec<ConnectionProfile>> {
        let mut stmt = self
            .db
            .prepare("SELECT id, data FROM connection_profiles ORDER BY id LIMIT 1001")?;
        let mut rows = stmt.query([])?;
        let mut profiles = Vec::new();
        while let Some(row) = rows.next()? {
            if profiles.len() == MAX_PROFILES {
                return Err(StorageError::ResourceLimit);
            }
            profiles.push(decode_profile(row)?);
        }
        profiles.sort_by_cached_key(|profile| (profile.name.to_lowercase(), profile.id.clone()));
        Ok(profiles)
    }
    pub fn duplicate_profile(
        &mut self,
        source: &str,
        id: &str,
        name: &str,
    ) -> Result<ConnectionProfile> {
        let mut profile = self.profile(source)?.ok_or(StorageError::ProfileMissing)?;
        profile.id = id.into();
        profile.name = name.into();
        profile.assistant = AssistantAccess::Off;
        profile.credential_ref = None;
        profile.ssh_credential_ref = None;
        profile.ssh_private_key_ref = None;
        profile.tls_credential_ref = None;
        profile.proxy_credential_ref = None;
        profile.ssh_jump_credential_refs.clear();
        profile.ssh_jump_private_key_refs.clear();
        let data = encode_profile(&profile)?;
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        check_profile_capacity(&tx)?;
        tx.execute(
            "INSERT INTO connection_profiles(id,data) VALUES (?1,?2)",
            params![id, data],
        )?;
        tx.commit()?;
        Ok(profile)
    }
    pub fn delete_profile(&mut self, id: &str) -> Result<bool> {
        validate_field(id, 256)?;
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let previous = credential_references(&tx, id)?;
        let removed = tx.execute("DELETE FROM connection_profiles WHERE id=?1", [id])? != 0;
        tx.execute("DELETE FROM metadata_cache WHERE profile_id=?1", [id])?;
        for reference in previous {
            enqueue_cleanup(&tx, &reference)?;
        }
        tx.commit()?;
        Ok(removed)
    }
    pub fn pending_credential_cleanup(&self) -> Result<Vec<String>> {
        let mut statement = self.db.prepare(
            "SELECT reference FROM pending_credential_cleanup ORDER BY reference LIMIT 4097",
        )?;
        let mut rows = statement.query([])?;
        let mut refs = Vec::new();
        while let Some(row) = rows.next()? {
            if refs.len() == 4096 {
                return Err(StorageError::ResourceLimit);
            }
            let reference = row
                .get_ref(0)?
                .as_str()
                .map_err(|_| StorageError::InvalidProfile)?;
            validate_field(reference, 256)?;
            refs.push(reference.to_owned());
        }
        Ok(refs)
    }
    pub fn acknowledge_credential_cleanup(&mut self, reference: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM pending_credential_cleanup WHERE reference=?1",
            [reference],
        )?;
        Ok(())
    }
    pub fn queue_credential_cleanup(&mut self, reference: &str) -> Result<()> {
        validate_field(reference, 256)?;
        enqueue_cleanup(&self.db, reference)
    }
    pub fn credential_is_referenced(&self, reference: &str) -> Result<bool> {
        Ok(self.profiles()?.iter().any(|p| {
            p.credential_ref.as_deref() == Some(reference)
                || p.ssh_credential_ref.as_deref() == Some(reference)
                || p.ssh_private_key_ref.as_deref() == Some(reference)
                || p.tls_credential_ref.as_deref() == Some(reference)
                || p.proxy_credential_ref.as_deref() == Some(reference)
                || p.ssh_jump_credential_refs
                    .values()
                    .any(|value| value == reference)
                || p.ssh_jump_private_key_refs
                    .values()
                    .any(|value| value == reference)
        }))
    }
    pub fn set_setting<T: Serialize>(&mut self, key: &str, value: &T) -> Result<()> {
        if key == "history_policy"
            || key == "editor_preferences"
            || key == "query_preferences"
            || key == "assistant_preferences"
            || key == "appearance_layout"
            || key == "result_column_layouts"
        {
            return Err(StorageError::ReservedSetting);
        }
        self.db.execute("INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, encode_bounded(value, MAX_SETTING_BYTES)?])?;
        Ok(())
    }
    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let mut stmt = self.db.prepare("SELECT value FROM settings WHERE key=?1")?;
        let mut rows = stmt.query([key])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let data = bounded_data(row, 0, MAX_SETTING_BYTES, &mut 0)?;
        Ok(Some(serde_json::from_str(data)?))
    }

    pub fn save_workspace(&mut self, documents: &[EditorDocument]) -> Result<()> {
        validate_workspace(documents)?;
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM editor_documents", [])?;
        tx.execute("DELETE FROM settings WHERE key='workspace_active_tab'", [])?;
        for (position, document) in documents.iter().enumerate() {
            tx.execute(
                "INSERT INTO editor_documents(id,position,data) VALUES (?1,?2,?3)",
                params![
                    document.id,
                    position as i64,
                    serde_json::to_string(document)?
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn restore_workspace(&self) -> Result<Vec<EditorDocument>> {
        let mut stmt = self
            .db
            .prepare("SELECT id,position,data FROM editor_documents ORDER BY position LIMIT 129")?;
        let mut rows = stmt.query([])?;
        let mut documents = Vec::new();
        let mut total = 0;
        while let Some(row) = rows.next()? {
            if documents.len() == MAX_WORKSPACE_DOCUMENTS {
                return Err(StorageError::ResourceLimit);
            }
            let data = bounded_data(row, 2, MAX_RECORD_BYTES, &mut total)?;
            let document: EditorDocument =
                serde_json::from_str(data).map_err(|_| StorageError::InvalidDocument)?;
            document.validate()?;
            if row.get_ref(0)?.as_str().ok() != Some(document.id.as_str())
                || row.get::<_, i64>(1)? != documents.len() as i64
            {
                return Err(StorageError::InvalidDocument);
            }
            documents.push(document);
        }
        Ok(documents)
    }
    pub fn save_workspace_tabs(&mut self, snapshot: &WorkspaceSnapshot) -> Result<()> {
        validate_workspace_tabs(snapshot)?;
        let tx = self.db.transaction()?;
        workspace_update::write_changed_tabs(&tx, snapshot)?;
        tx.commit()?;
        Ok(())
    }
    pub fn restore_workspace_tabs(&self) -> Result<WorkspaceSnapshot> {
        let mut stmt = self
            .db
            .prepare("SELECT id,position,data FROM editor_documents ORDER BY position LIMIT 129")?;
        let mut rows = stmt.query([])?;
        let mut tabs = Vec::new();
        let mut total = 0;
        while let Some(row) = rows.next()? {
            if tabs.len() == MAX_WORKSPACE_DOCUMENTS {
                return Err(StorageError::ResourceLimit);
            }
            let data = bounded_data(row, 2, MAX_RECORD_BYTES, &mut total)?;
            let (tab, expected_id, legacy_id): (WorkspaceTab, String, Option<String>) =
                match serde_json::from_str::<WorkspaceTab>(data) {
                    Ok(tab) => {
                        let id = tab.storage_row_id(tabs.len());
                        let legacy = match &tab {
                            WorkspaceTab::Sql(d) => d.id.clone(),
                            WorkspaceTab::Object(o) => {
                                format!("object:{}:{}:{}", o.profile_id, o.object_type, o.object_id)
                            }
                        };
                        (tab, id, Some(legacy))
                    }
                    Err(_) => {
                        let document: EditorDocument = serde_json::from_str(data)
                            .map_err(|_| StorageError::InvalidDocument)?;
                        let id = document.id.clone();
                        (WorkspaceTab::Sql(document), id, None)
                    }
                };
            tab.validate()?;
            let row_id = row.get_ref(0)?.as_str().ok();
            if (row_id != Some(expected_id.as_str())
                && row_id != Some(tab.storage_id().as_str())
                && row_id != legacy_id.as_deref())
                || row.get::<_, i64>(1)? != tabs.len() as i64
            {
                return Err(StorageError::InvalidDocument);
            }
            tabs.push(tab);
        }
        let active_index = self.setting::<usize>("workspace_active_tab")?.unwrap_or(0);
        let snapshot = WorkspaceSnapshot { tabs, active_index };
        validate_workspace_tabs(&snapshot)?;
        Ok(snapshot)
    }
    pub fn history_policy(&self) -> Result<HistoryPolicy> {
        let policy: HistoryPolicy = self.setting("history_policy")?.unwrap_or_default();
        policy.validate()?;
        Ok(policy)
    }
    pub fn set_history_policy(&mut self, policy: HistoryPolicy) -> Result<()> {
        policy.validate()?;
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO settings(key,value) VALUES ('history_policy',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [serde_json::to_string(&policy)?])?;
        prune(&tx, &policy, unix_now())?;
        tx.commit()?;
        Ok(())
    }
    pub fn record_history(&mut self, entry: &HistoryEntry, now: i64) -> Result<bool> {
        let policy = self.history_policy()?;
        if !policy.enabled {
            return Ok(false);
        }
        entry.validate()?;
        let data = encode_bounded(entry, MAX_COLLECTION_BYTES)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO query_history(id,timestamp,data) VALUES (?1,?2,?3)",
            params![entry.id, entry.timestamp, data],
        )?;
        prune(&tx, &policy, now)?;
        tx.commit()?;
        Ok(true)
    }
    fn prune_history_by(&mut self, policy: &HistoryPolicy, now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        prune(&tx, policy, now)?;
        tx.commit()?;
        Ok(())
    }
    pub fn prune_history(&mut self, now: i64) -> Result<()> {
        let policy = self.history_policy()?;
        self.prune_history_by(&policy, now)
    }
    pub fn history(&self, limit: u32, offset: u32) -> Result<Vec<HistoryEntry>> {
        self.history_policy()?;
        validate_history_page(limit, offset)?;
        let mut stmt = self.db.prepare("SELECT id,timestamp,data FROM query_history ORDER BY timestamp DESC,rowid DESC LIMIT ?1 OFFSET ?2")?;
        let mut rows = stmt.query(params![limit, offset])?;
        let mut entries = Vec::new();
        let mut total = 0;
        while let Some(row) = rows.next()? {
            let data = row
                .get_ref(2)?
                .as_str()
                .map_err(|_| StorageError::InvalidDocument)?;
            if data.len() > MAX_COLLECTION_BYTES - total {
                if entries.is_empty() {
                    return Err(StorageError::ResourceLimit);
                }
                break;
            }
            total += data.len();
            let entry: HistoryEntry =
                serde_json::from_str(data).map_err(|_| StorageError::InvalidDocument)?;
            entry.validate()?;
            if row.get_ref(0)?.as_str().ok() != Some(entry.id.as_str())
                || row.get::<_, i64>(1)? != entry.timestamp
            {
                return Err(StorageError::InvalidDocument);
            }
            entries.push(entry);
        }
        Ok(entries)
    }
    pub fn search_history(
        &self,
        query: &str,
        limit: u32,
        offset: u64,
    ) -> Result<HistorySearchResult> {
        const MAX_SCAN_ROWS: usize = 1024;
        const MAX_SCAN_BYTES: usize = MAX_COLLECTION_BYTES;
        self.history_policy()?;
        validate_history_search(query, limit, offset)?;
        let needle = query.to_lowercase();
        let cursor_timestamp = if offset == 0 {
            None
        } else {
            Some(
                self.db
                    .query_row(
                        "SELECT timestamp FROM query_history WHERE rowid = ?1",
                        [offset as i64],
                        |row| row.get::<_, i64>(0),
                    )
                    .optional()?
                    .ok_or(StorageError::StaleHistoryCursor)?,
            )
        };
        let mut stmt = self.db.prepare(if cursor_timestamp.is_some() {
            "SELECT id,timestamp,data,rowid FROM query_history \
             WHERE (timestamp,rowid) < (?1,?2) \
             ORDER BY timestamp DESC,rowid DESC LIMIT ?3"
        } else {
            "SELECT id,timestamp,data,rowid FROM query_history \
             ORDER BY timestamp DESC,rowid DESC LIMIT ?1"
        })?;
        let mut rows = if let Some(timestamp) = cursor_timestamp {
            stmt.query(params![timestamp, offset as i64, MAX_SCAN_ROWS as i64 + 1])?
        } else {
            stmt.query([MAX_SCAN_ROWS as i64 + 1])?
        };
        let mut entries = Vec::new();
        let mut scanned_bytes = 0_usize;
        let mut scanned_rows = 0_usize;
        let mut incomplete = false;
        let mut next_offset = offset;
        while let Some(row) = rows.next()? {
            if scanned_rows == MAX_SCAN_ROWS {
                incomplete = true;
                break;
            }
            let data = row
                .get_ref(2)?
                .as_str()
                .map_err(|_| StorageError::InvalidDocument)?;
            if data.len() > MAX_SCAN_BYTES {
                return Err(StorageError::ResourceLimit);
            }
            if data.len() > MAX_SCAN_BYTES - scanned_bytes {
                incomplete = true;
                break;
            }
            scanned_rows += 1;
            scanned_bytes += data.len();
            let entry: HistoryEntry =
                serde_json::from_str(data).map_err(|_| StorageError::InvalidDocument)?;
            entry.validate()?;
            if row.get_ref(0)?.as_str().ok() != Some(entry.id.as_str())
                || row.get::<_, i64>(1)? != entry.timestamp
            {
                return Err(StorageError::InvalidDocument);
            }
            let matches = entry.sql.to_lowercase().contains(&needle);
            if matches && entries.len() == limit as usize {
                incomplete = true;
                break;
            }
            let rowid = row.get::<_, i64>(3)?;
            if rowid <= 0 {
                return Err(StorageError::InvalidDocument);
            }
            next_offset = rowid as u64;
            if matches {
                entries.push(entry);
            }
        }
        Ok(HistorySearchResult {
            entries,
            incomplete,
            next_offset,
        })
    }
    pub fn clear_history(&mut self) -> Result<()> {
        self.db.execute("DELETE FROM query_history", [])?;
        Ok(())
    }
}

fn prune(tx: &rusqlite::Transaction<'_>, policy: &HistoryPolicy, now: i64) -> Result<()> {
    let cutoff = now.saturating_sub(i64::from(policy.max_age_days) * 86400);
    tx.execute("DELETE FROM query_history WHERE timestamp < ?1", [cutoff])?;
    tx.execute("DELETE FROM query_history WHERE rowid IN (SELECT rowid FROM query_history ORDER BY timestamp DESC,rowid DESC LIMIT -1 OFFSET ?1)", [policy.max_records])?;
    Ok(())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

impl std::fmt::Debug for EditorDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EditorDocument([REDACTED])")
    }
}
impl std::fmt::Debug for HistoryEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HistoryEntry([REDACTED])")
    }
}

macro_rules! server_options {
    ($kind:ident($($field:ident),+), [$tls:ident, $ssh:ident, $password:ident, $ssh_secret:ident]) => {
        ConnectionOptions::$kind {
            $($field: $field.clone(),)+
            proxy_secret: None,
            password: $password,
            ssh_secret: $ssh_secret,
            ssh_private_key: None,
            ssh_jump_secrets: Default::default(),
            ssh_jump_private_keys: Default::default(),
            ssh: $ssh.clone(),
            tls: $tls.mode.clone(),
            root_certificate: $tls.root_certificate_path.as_ref().map(Into::into),
            tls_identity: $tls.identity(),
        }
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileLogin {
    driver: &'static str,
    host: String,
    port: u16,
    user: String,
    tunnel: Option<(String, u16, String)>,
}

impl ProfileConfiguration {
    pub fn login(&self) -> Option<ProfileLogin> {
        let (host, port, user) = match self {
            Self::Sqlite { .. } | Self::Duckdb { .. } => return None,
            Self::Mysql {
                host, port, user, ..
            }
            | Self::Mariadb {
                host, port, user, ..
            }
            | Self::Oracle {
                host, port, user, ..
            }
            | Self::SqlServer {
                host, port, user, ..
            }
            | Self::ClickHouse {
                host, port, user, ..
            }
            | Self::Nosql {
                host, port, user, ..
            }
            | Self::Postgres {
                host, port, user, ..
            } => (host, *port, user),
        };
        Some(ProfileLogin {
            driver: self.driver_id(),
            host: host.clone(),
            port,
            user: user.clone(),
            tunnel: self
                .ssh()
                .map(|ssh| (ssh.host.clone(), ssh.port, ssh.user.clone())),
        })
    }
    pub fn driver_id(&self) -> &'static str {
        match self {
            Self::Sqlite { .. } => "sqlite",
            Self::Duckdb { .. } => "duckdb",
            Self::Mysql { .. } => "mysql",
            Self::Mariadb { .. } => "mariadb",
            Self::Oracle { .. } => "oracle",
            Self::SqlServer { .. } => "sqlserver",
            Self::ClickHouse { .. } => "clickhouse",
            Self::Nosql { engine, .. } => engine.traits().id,
            Self::Postgres { .. } => "postgres",
        }
    }
    fn required_schema(&self) -> Option<i64> {
        match self {
            Self::Mariadb { .. } => Some(MARIADB_PROFILES_SCHEMA),
            Self::Oracle { .. } => Some(ORACLE_PROFILES_SCHEMA),
            Self::SqlServer { .. } => Some(SQL_SERVER_PROFILES_SCHEMA),
            Self::Duckdb { .. } => Some(DUCKDB_PROFILES_SCHEMA),
            Self::ClickHouse { .. } => Some(CLICKHOUSE_PROFILES_SCHEMA),
            Self::Nosql { .. } => Some(NOSQL_PROFILES_SCHEMA),
            Self::Sqlite { .. } | Self::Mysql { .. } | Self::Postgres { .. } => None,
        }
    }
    pub fn ssh(&self) -> Option<&SshTunnel> {
        match self {
            Self::Sqlite { .. } | Self::Duckdb { .. } => None,
            Self::Mysql { ssh, .. }
            | Self::Mariadb { ssh, .. }
            | Self::Oracle { ssh, .. }
            | Self::SqlServer { ssh, .. }
            | Self::ClickHouse { ssh, .. }
            | Self::Nosql { ssh, .. }
            | Self::Postgres { ssh, .. } => ssh.as_ref(),
        }
    }
    pub fn proxy(&self) -> Option<&choscordb_driver_api::SocksProxy> {
        match self {
            Self::Sqlite { .. } | Self::Duckdb { .. } => None,
            Self::Mysql { proxy, .. }
            | Self::Mariadb { proxy, .. }
            | Self::Oracle { proxy, .. }
            | Self::SqlServer { proxy, .. }
            | Self::ClickHouse { proxy, .. }
            | Self::Nosql { proxy, .. }
            | Self::Postgres { proxy, .. } => proxy.as_ref(),
        }
    }
    pub fn connection_options(
        &self,
        password: Option<Secret>,
        ssh_secret: Option<Secret>,
    ) -> ConnectionOptions {
        match self {
            Self::Sqlite { path, read_only } => ConnectionOptions::Sqlite {
                path: path.into(),
                read_only: *read_only,
            },
            Self::Duckdb { path, read_only } => ConnectionOptions::Duckdb {
                path: path.into(),
                read_only: *read_only,
            },
            Self::Mysql {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => server_options!(
                Mysql(proxy, host, port, database, user),
                [tls, ssh, password, ssh_secret]
            ),
            Self::Mariadb {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => server_options!(
                Mariadb(proxy, host, port, database, user),
                [tls, ssh, password, ssh_secret]
            ),
            Self::Oracle {
                proxy,
                host,
                port,
                service,
                user,
                tls,
                ssh,
            } => ConnectionOptions::Oracle {
                proxy: proxy.clone(),
                proxy_secret: None,
                host: host.clone(),
                port: *port,
                service: service.clone(),
                user: user.clone(),
                password,
                ssh_secret,
                ssh_private_key: None,
                ssh_jump_secrets: Default::default(),
                ssh_jump_private_keys: Default::default(),
                ssh: ssh.clone(),
                tls: tls.clone(),
                root_certificate: None,
                tls_identity: None,
            },
            Self::SqlServer {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => ConnectionOptions::SqlServer {
                proxy: proxy.clone(),
                proxy_secret: None,
                host: host.clone(),
                port: *port,
                database: database.clone(),
                user: user.clone(),
                password,
                ssh_secret,
                ssh_private_key: None,
                ssh_jump_secrets: Default::default(),
                ssh_jump_private_keys: Default::default(),
                ssh: ssh.clone(),
                tls: tls.clone(),
                root_certificate: None,
                tls_identity: None,
            },
            Self::ClickHouse {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => server_options!(
                ClickHouse(proxy, host, port, database, user),
                [tls, ssh, password, ssh_secret]
            ),
            Self::Nosql {
                engine,
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => server_options!(
                Nosql(engine, proxy, host, port, database, user),
                [tls, ssh, password, ssh_secret]
            ),
            Self::Postgres {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => server_options!(
                Postgres(proxy, host, port, database, user),
                [tls, ssh, password, ssh_secret]
            ),
        }
    }
}

pub const MAX_PROFILES: usize = 1000;
pub const MAX_PROFILE_BYTES: usize = 64 * 1024;

fn validate_hop_references(references: &std::collections::BTreeMap<String, String>) -> Result<()> {
    if references.len() > 5 {
        return Err(StorageError::InvalidProfile);
    }
    for (id, reference) in references {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        {
            return Err(StorageError::InvalidProfile);
        }
        validate_field(reference, 256)?;
    }
    Ok(())
}
fn validate_field(value: &str, limit: usize) -> Result<()> {
    if value.trim().is_empty() || value.contains('\0') {
        return Err(StorageError::InvalidProfile);
    }
    if value.len() > limit {
        return Err(StorageError::ResourceLimit);
    }
    Ok(())
}
fn validate_server_endpoint(host: &str, tls: &TlsMode, ssh: Option<&SshTunnel>) -> Result<()> {
    if host.starts_with('/') {
        validate_field(host, 16 * 1024)?;
        if !matches!(tls, TlsMode::Disable | TlsMode::Prefer) || ssh.is_some() {
            return Err(StorageError::InvalidProfile);
        }
        Ok(())
    } else {
        choscordb_driver_api::tcp_host(host)
            .map(|_| ())
            .map_err(|_| StorageError::InvalidProfile)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionTags<'a> {
    pub name: &'a str,
    pub environment: ConnectionEnvironment,
    pub environment_label: Option<&'a str>,
    pub color: ConnectionColor,
}

impl ConnectionTags<'_> {
    pub fn tone(&self) -> Option<ConnectionTone> {
        Some(match (self.color, self.environment) {
            (ConnectionColor::Neutral, _) => ConnectionTone::Neutral,
            (ConnectionColor::Blue, _) => ConnectionTone::Brand,
            (ConnectionColor::Green, _) => ConnectionTone::Success,
            (ConnectionColor::Orange, _) => ConnectionTone::Warning,
            (ConnectionColor::Red, _) => ConnectionTone::Danger,
            (ConnectionColor::Automatic, ConnectionEnvironment::None) => return None,
            (ConnectionColor::Automatic, ConnectionEnvironment::Local) => ConnectionTone::Neutral,
            (
                ConnectionColor::Automatic,
                ConnectionEnvironment::Development | ConnectionEnvironment::Testing,
            ) => ConnectionTone::Success,
            (ConnectionColor::Automatic, ConnectionEnvironment::Staging) => ConnectionTone::Warning,
            (ConnectionColor::Automatic, ConnectionEnvironment::Production) => {
                ConnectionTone::Danger
            }
            (ConnectionColor::Automatic, ConnectionEnvironment::Custom) => ConnectionTone::Brand,
        })
    }

    pub fn tag_label(&self) -> Option<String> {
        match self.environment {
            ConnectionEnvironment::None => None,
            ConnectionEnvironment::Custom => self.environment_label.map(str::to_owned),
            environment => Some(environment.label().into()),
        }
    }

    pub fn chip_label(&self) -> Option<String> {
        self.tag_label()
            .or_else(|| self.tone().map(|_| self.name.to_owned()))
    }
}

impl ConnectionProfile {
    pub fn tags(&self) -> ConnectionTags<'_> {
        ConnectionTags {
            name: &self.name,
            environment: self.environment,
            environment_label: self.environment_label.as_deref(),
            color: self.color,
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_field(&self.id, 256)?;
        validate_field(&self.name, 1024)?;
        let custom = self.environment == ConnectionEnvironment::Custom;
        match &self.environment_label {
            Some(label)
                if custom
                    && !label.trim().is_empty()
                    && label.len() <= MAX_ENVIRONMENT_LABEL_BYTES
                    && !label.chars().any(char::is_control) => {}
            None if !custom => {}
            _ => return Err(StorageError::InvalidProfile),
        }
        validate_hop_references(&self.ssh_jump_credential_refs)?;
        validate_hop_references(&self.ssh_jump_private_key_refs)?;
        let ssh = self.configuration.ssh();
        let credential_hops = ssh
            .into_iter()
            .flat_map(|ssh| &ssh.options.jump_hosts)
            .filter(|hop| hop.authentication.uses_secret())
            .filter_map(|hop| hop.id.as_deref())
            .collect::<std::collections::BTreeSet<_>>();
        if self
            .ssh_jump_credential_refs
            .keys()
            .any(|id| !credential_hops.contains(id.as_str()))
        {
            return Err(StorageError::InvalidProfile);
        }
        let inline_target = ssh.is_some_and(|ssh| {
            ssh.authentication == choscordb_driver_api::SshAuthentication::PublicKey
                && ssh.identity_source == choscordb_driver_api::SshIdentitySource::Inline
        });
        if self.ssh_private_key_ref.is_some() && !inline_target {
            return Err(StorageError::InvalidProfile);
        }
        let inline_hops = ssh
            .into_iter()
            .flat_map(|ssh| &ssh.options.jump_hosts)
            .filter(|hop| {
                hop.authentication == choscordb_driver_api::SshJumpAuthentication::PublicKey
                    && hop.identity_source == choscordb_driver_api::SshIdentitySource::Inline
            })
            .filter_map(|hop| hop.id.as_deref())
            .collect::<std::collections::BTreeSet<_>>();
        if self
            .ssh_jump_private_key_refs
            .keys()
            .any(|id| !inline_hops.contains(id.as_str()))
        {
            return Err(StorageError::InvalidProfile);
        }
        for field in [
            &self.group_id,
            &self.credential_ref,
            &self.ssh_credential_ref,
            &self.ssh_private_key_ref,
            &self.tls_credential_ref,
            &self.proxy_credential_ref,
        ]
        .into_iter()
        .flatten()
        {
            validate_field(field, 16 * 1024)?;
        }
        match &self.configuration {
            ProfileConfiguration::Sqlite { path, read_only } => {
                validate_field(path, 16 * 1024)?;
                if path.starts_with("file:") {
                    choscordb_driver_api::validate_sqlite_uri(path, *read_only)
                        .map_err(|_| StorageError::InvalidProfile)?;
                }
            }
            ProfileConfiguration::Duckdb { path, .. } => validate_field(path, 16 * 1024)?,
            ProfileConfiguration::Mysql {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            }
            | ProfileConfiguration::Mariadb {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            }
            | ProfileConfiguration::ClickHouse {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            }
            | ProfileConfiguration::Nosql {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
                ..
            } => {
                if let Some(ssh) = ssh {
                    ssh.validate().map_err(|_| StorageError::InvalidProfile)?;
                }
                if matches!(
                    self.configuration,
                    ProfileConfiguration::ClickHouse { .. } | ProfileConfiguration::Nosql { .. }
                ) {
                    choscordb_driver_api::tcp_host(host)
                        .map_err(|_| StorageError::InvalidProfile)?;
                } else {
                    validate_server_endpoint(host, &tls.mode, ssh.as_ref())?;
                }
                validate_route(proxy.as_ref(), host, *port, ssh.is_some())?;
                validate_field(host, 16 * 1024)?;
                if !user.is_empty() {
                    validate_field(user, 16 * 1024)?;
                }
                if !database.is_empty() {
                    validate_field(database, 16 * 1024)?;
                }
                validate_tls_paths(tls)?;
            }
            ProfileConfiguration::Oracle {
                proxy,
                host,
                port,
                service,
                user,
                tls: _,
                ssh,
            } => {
                if let Some(ssh) = ssh {
                    ssh.validate().map_err(|_| StorageError::InvalidProfile)?;
                }
                choscordb_driver_api::tcp_host(host).map_err(|_| StorageError::InvalidProfile)?;
                validate_route(proxy.as_ref(), host, *port, ssh.is_some())?;
                validate_field(user, 16 * 1024)?;
                service
                    .validate()
                    .map_err(|_| StorageError::InvalidProfile)?;
            }
            ProfileConfiguration::SqlServer {
                proxy,
                host,
                port,
                database,
                user,
                tls: _,
                ssh,
            } => {
                if let Some(ssh) = ssh {
                    ssh.validate().map_err(|_| StorageError::InvalidProfile)?;
                }
                choscordb_driver_api::tcp_host(host).map_err(|_| StorageError::InvalidProfile)?;
                validate_route(proxy.as_ref(), host, *port, ssh.is_some())?;
                validate_field(user, 16 * 1024)?;
                if !database.is_empty() {
                    validate_field(database, 16 * 1024)?;
                }
            }
            ProfileConfiguration::Postgres {
                proxy,
                host,
                port,
                database,
                user,
                tls,
                ssh,
            } => {
                if let Some(ssh) = ssh {
                    ssh.validate().map_err(|_| StorageError::InvalidProfile)?;
                }
                validate_server_endpoint(host, &tls.mode, ssh.as_ref())?;
                validate_route(proxy.as_ref(), host, *port, ssh.is_some())?;
                validate_field(host, 16 * 1024)?;
                validate_field(user, 16 * 1024)?;
                if !database.is_empty() {
                    validate_field(database, 16 * 1024)?;
                }
                validate_tls_paths(tls)?;
            }
        }
        Ok(())
    }
}
fn validate_route(
    proxy: Option<&choscordb_driver_api::SocksProxy>,
    host: &str,
    port: u16,
    tunnelled: bool,
) -> Result<()> {
    if let Some(proxy) = proxy {
        proxy
            .validate_transport(host, port, tunnelled)
            .map_err(|_| StorageError::InvalidProfile)?;
    }
    if port == 0 {
        return Err(StorageError::InvalidProfile);
    }
    Ok(())
}
fn validate_tls_paths(tls: &PostgresTls) -> Result<()> {
    [
        &tls.client_identity_path,
        &tls.root_certificate_path,
        &tls.client_key_path,
    ]
    .into_iter()
    .flatten()
    .try_for_each(|path| validate_field(path, 16 * 1024))
}
fn check_profile_capacity(db: &Connection) -> Result<()> {
    let count: i64 = db.query_row(
        "SELECT count(*) FROM (SELECT 1 FROM connection_profiles LIMIT 1000)",
        [],
        |r| r.get(0),
    )?;
    if count >= MAX_PROFILES as i64 {
        return Err(StorageError::ResourceLimit);
    }
    Ok(())
}
fn encode_profile(profile: &ConnectionProfile) -> Result<String> {
    profile.validate()?;
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            if self.0 > MAX_PROFILE_BYTES {
                return Err(std::io::Error::other("profile size limit"));
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Counter(0);
    serde_json::to_writer(&mut count, profile).map_err(|_| StorageError::ResourceLimit)?;
    let mut bytes = Vec::with_capacity(count.0);
    serde_json::to_writer(&mut bytes, profile)?;
    String::from_utf8(bytes).map_err(|_| StorageError::InvalidProfile)
}
fn without_retired_authentication(data: &str) -> Option<ConnectionProfile> {
    let mut stored: serde_json::Value = serde_json::from_str(data).ok()?;
    stored.as_object_mut()?.remove("authentication")?;
    let user = stored.pointer_mut("/configuration/user")?;
    if user == "" {
        *user = USER_AFTER_RETIRED_PASSWORD_FILE.into();
    }
    serde_json::from_value(stored).ok()
}
fn decode_profile(row: &rusqlite::Row<'_>) -> Result<ConnectionProfile> {
    let data = row
        .get_ref(1)?
        .as_str()
        .map_err(|_| StorageError::InvalidProfile)?;
    if data.len() > MAX_PROFILE_BYTES {
        return Err(StorageError::ResourceLimit);
    }
    let profile: ConnectionProfile = serde_json::from_str(data)
        .or_else(|error| without_retired_authentication(data).ok_or(error))
        .map_err(|_| StorageError::InvalidProfile)?;
    profile.validate()?;
    let id = row
        .get_ref(0)?
        .as_str()
        .map_err(|_| StorageError::InvalidProfile)?;
    if id != profile.id {
        return Err(StorageError::InvalidProfile);
    }
    Ok(profile)
}

fn enqueue_cleanup(db: &Connection, reference: &str) -> Result<()> {
    let (count, exists): (i64, bool) = db.query_row("SELECT (SELECT count(*) FROM pending_credential_cleanup), EXISTS(SELECT 1 FROM pending_credential_cleanup WHERE reference=?1)", [reference], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if exists {
        return Ok(());
    }
    if count >= 4096 {
        return Err(StorageError::ResourceLimit);
    }
    db.execute(
        "INSERT OR IGNORE INTO pending_credential_cleanup(reference) VALUES (?1)",
        [reference],
    )?;
    Ok(())
}

fn credential_references(db: &Connection, id: &str) -> Result<Vec<String>> {
    let mut statement = db.prepare("SELECT id,data FROM connection_profiles WHERE id=?1")?;
    let mut rows = statement.query([id])?;
    rows.next()?
        .map(decode_profile)
        .transpose()
        .map(|profile| profile.map_or_else(Vec::new, |profile| profile.credential_references()))
}

pub const MAX_SQL_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_WORKSPACE_DOCUMENTS: usize = 128;
pub const MAX_HISTORY_PAGE: u32 = 1000;
pub const MAX_COLLECTION_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_RECORD_BYTES: usize = MAX_SQL_BYTES * 6 + 64 * 1024;
pub const MAX_SETTING_BYTES: usize = 64 * 1024;
fn document_field(value: &str, max: usize) -> Result<()> {
    validate_field(value, max).map_err(|e| match e {
        StorageError::InvalidProfile => StorageError::InvalidDocument,
        other => other,
    })
}
impl EditorDocument {
    pub fn validate(&self) -> Result<()> {
        document_field(&self.id, 256)?;
        document_field(&self.title, 1024)?;
        if let Some(id) = &self.profile_id {
            document_field(id, 256)?;
        }
        if let Some(path) = &self.file_path {
            document_field(path, 16 * 1024)?;
        }
        if self.sql.len() > MAX_SQL_BYTES {
            return Err(StorageError::ResourceLimit);
        }
        for offset in [self.cursor_offset, self.selection_anchor] {
            let offset = usize::try_from(offset).map_err(|_| StorageError::InvalidDocument)?;
            if !self.sql.is_char_boundary(offset) {
                return Err(StorageError::InvalidDocument);
            }
        }
        Ok(())
    }
}
impl HistoryEntry {
    pub fn validate(&self) -> Result<()> {
        document_field(&self.id, 256)?;
        if let Some(id) = &self.profile_id {
            document_field(id, 256)?;
        }
        if self.sql.len() > MAX_SQL_BYTES {
            return Err(StorageError::ResourceLimit);
        }
        encoded_size(self, MAX_COLLECTION_BYTES)?;
        Ok(())
    }
}
pub fn validate_workspace(documents: &[EditorDocument]) -> Result<usize> {
    if documents.len() > MAX_WORKSPACE_DOCUMENTS {
        return Err(StorageError::ResourceLimit);
    }
    let mut ids = std::collections::HashSet::new();
    let mut total = 0usize;
    for document in documents {
        document.validate()?;
        if !ids.insert(&document.id) {
            return Err(StorageError::InvalidDocument);
        }
        total = total.saturating_add(encoded_size(document, MAX_RECORD_BYTES)?);
        if total > MAX_COLLECTION_BYTES {
            return Err(StorageError::ResourceLimit);
        }
    }
    Ok(total)
}
impl WorkspaceTab {
    fn storage_id(&self) -> String {
        match self {
            Self::Sql(d) => format!("sql:{}", d.id),
            Self::Object(o) => format!(
                "object:{}:{}:{}:{}:{}:{}",
                o.profile_id.len(),
                o.profile_id,
                o.object_type.len(),
                o.object_type,
                o.object_id.len(),
                o.object_id
            ),
        }
    }
    fn storage_row_id(&self, position: usize) -> String {
        match self {
            Self::Sql(_) => self.storage_id(),
            Self::Object(_) => format!("{}:tab:{position}", self.storage_id()),
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Sql(d) => d.validate(),
            Self::Object(o) => {
                document_field(&o.profile_id, 264)?;
                document_field(&o.object_type, 128)?;
                document_field(&o.object_id, 16 * 1024)?;
                document_field(&o.label, 1024)?;
                let traits = choscordb_driver_api::object_kind_traits(&o.object_type);
                let diagram = traits.diagram || traits.schema_diagram;
                if o.pane > 6 || (o.pane == 5 && !diagram) {
                    return Err(StorageError::InvalidDocument);
                }
                document_field(&self.storage_id(), 16 * 1024 + 512)
            }
        }
    }
}
fn validate_active_tab(count: usize, active_index: usize) -> Result<()> {
    if active_index != 0 && active_index >= count {
        return Err(StorageError::InvalidDocument);
    }
    Ok(())
}
pub fn validate_workspace_tabs(snapshot: &WorkspaceSnapshot) -> Result<usize> {
    if snapshot.tabs.len() > MAX_WORKSPACE_DOCUMENTS {
        return Err(StorageError::ResourceLimit);
    }
    validate_active_tab(snapshot.tabs.len(), snapshot.active_index)?;
    let mut ids = std::collections::HashSet::new();
    let mut total = 0usize;
    for (position, tab) in snapshot.tabs.iter().enumerate() {
        tab.validate()?;
        document_field(&tab.storage_row_id(position), 16 * 1024 + 520)?;
        if matches!(tab, WorkspaceTab::Sql(_)) && !ids.insert(tab.storage_id()) {
            return Err(StorageError::InvalidDocument);
        }
        total = total.saturating_add(encoded_size(tab, MAX_RECORD_BYTES)?);
        if total > MAX_COLLECTION_BYTES {
            return Err(StorageError::ResourceLimit);
        }
    }
    Ok(total)
}
fn bounded_data<'a>(
    row: &'a rusqlite::Row<'_>,
    column: usize,
    limit: usize,
    total: &mut usize,
) -> Result<&'a str> {
    let data = row
        .get_ref(column)?
        .as_str()
        .map_err(|_| StorageError::InvalidDocument)?;
    *total = total.saturating_add(data.len());
    if data.len() > limit || *total > MAX_COLLECTION_BYTES {
        return Err(StorageError::ResourceLimit);
    }
    Ok(data)
}
fn encoded_size(value: &impl Serialize, limit: usize) -> Result<usize> {
    struct Counter {
        count: usize,
        limit: usize,
    }
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.count = self.count.saturating_add(bytes.len());
            if self.count > self.limit {
                return Err(std::io::Error::other("metadata resource limit"));
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter { count: 0, limit };
    serde_json::to_writer(&mut counter, value).map_err(|_| StorageError::ResourceLimit)?;
    Ok(counter.count)
}
fn encode_bounded(value: &impl Serialize, limit: usize) -> Result<String> {
    let size = encoded_size(value, limit)?;
    let mut bytes = Vec::with_capacity(size);
    serde_json::to_writer(&mut bytes, value)?;
    String::from_utf8(bytes).map_err(|_| StorageError::InvalidDocument)
}

pub const MIN_HISTORY_DAYS: u32 = 1;
pub const MIN_HISTORY_RECORDS: u32 = 1;

impl HistoryPolicy {
    pub fn validate(&self) -> Result<()> {
        if self.max_age_days < MIN_HISTORY_DAYS || self.max_records < MIN_HISTORY_RECORDS {
            return Err(StorageError::InvalidRetention);
        }
        Ok(())
    }
}
pub fn validate_history_page(limit: u32, _offset: u32) -> Result<()> {
    if limit > MAX_HISTORY_PAGE {
        return Err(StorageError::ResourceLimit);
    }
    Ok(())
}
