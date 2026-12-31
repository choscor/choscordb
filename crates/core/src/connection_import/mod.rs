use crate::connection_url::{ConnectionDetails, finished};
use crate::profile_draft::{
    DraftSecrets, ProfileDraft, SecretDraft, certificate_files_unsupported, driver_form,
    field_error,
};
use choscordb_driver_api::NosqlEngine;
use choscordb_storage::{ConnectionEnvironment, MAX_PROFILE_FOLDER_NAME_BYTES, SafetyLevel};
use std::path::{Path, PathBuf};

mod datagrip;
mod dbeaver;
mod sealed_export;
mod sources;
mod tableplus;
mod xml;

pub use sources::{ImportLocations, ImportSource, import_sources};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportFailure {
    Locked { tried: bool },
    Unreadable(String),
}

impl std::fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Locked { tried: false } => {
                "This file has a password. Enter the password that you chose for the export."
            }
            Self::Locked { tried: true } => {
                "The password does not open this file, or the file is damaged."
            }
            Self::Unreadable(reason) => reason,
        })
    }
}

impl std::error::Error for ImportFailure {}

impl From<String> for ImportFailure {
    fn from(reason: String) -> Self {
        Self::Unreadable(reason)
    }
}

impl From<&str> for ImportFailure {
    fn from(reason: &str) -> Self {
        Self::Unreadable(reason.into())
    }
}

pub const MAX_IMPORT_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_IMPORTED_CONNECTIONS: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportApp {
    TablePlus,
    DBeaver,
    DataGrip,
}

impl ImportApp {
    pub fn title(self) -> &'static str {
        match self {
            Self::TablePlus => "TablePlus",
            Self::DBeaver => "DBeaver",
            Self::DataGrip => "DataGrip",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedConnection {
    pub details: ConnectionDetails,
    pub folder: String,
    pub environment: ConnectionEnvironment,
}

impl ImportedConnection {
    pub fn safety(&self) -> SafetyLevel {
        if self.details.draft.read_only {
            SafetyLevel::ReadOnly
        } else {
            SafetyLevel::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedConnection {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPlan {
    pub app: ImportApp,
    pub connections: Vec<ImportedConnection>,
    pub skipped: Vec<SkippedConnection>,
    pub notes: Vec<String>,
    pub locked: bool,
}

impl ImportPlan {
    fn new(app: ImportApp) -> Self {
        Self {
            app,
            connections: Vec::new(),
            skipped: Vec::new(),
            notes: Vec::new(),
            locked: false,
        }
    }

    fn add(&mut self, name: String, connection: Result<ImportedConnection, String>) {
        match connection {
            Ok(connection) => match checked(&name, connection) {
                Ok(connection) => self.connections.push(connection),
                Err(reason) => self.skip(name, reason),
            },
            Err(reason) => self.skip(name, reason),
        }
    }

    fn skip(&mut self, name: String, reason: String) {
        self.skipped.push(SkippedConnection { name, reason });
    }

    pub fn password_note(&self) -> Option<&'static str> {
        if self.has_passwords() {
            return None;
        }
        Some(match self.app {
            ImportApp::TablePlus => {
                "Passwords are not imported. TablePlus keeps them in the system keychain. Enter each password after the import, or import a file from Export Connections in TablePlus that includes the passwords."
            }
            ImportApp::DBeaver => {
                "Passwords are not imported. This file has none that ChoscorDB can read. Enter each password after the import."
            }
            ImportApp::DataGrip => {
                "Passwords are not imported. DataGrip keeps them in the system keychain. Enter each password after the import."
            }
        })
    }

    pub fn has_passwords(&self) -> bool {
        self.connections.iter().any(|connection| {
            !connection.details.password.is_empty() || !connection.details.ssh_secret.is_empty()
        })
    }
}

pub fn read_import(
    path: &Path,
    password: &str,
    locations: &ImportLocations,
) -> Result<ImportPlan, ImportFailure> {
    let file = if path.is_dir() {
        connection_file_in(path).ok_or_else(|| {
            "This folder has no connections from TablePlus, DBeaver or DataGrip.".to_owned()
        })?
    } else {
        path.to_owned()
    };
    let plan = read_file(&file, password, locations)?;
    if plan.connections.is_empty() && plan.skipped.is_empty() {
        return Err("This file has no connections.".into());
    }
    if plan.connections.len() + plan.skipped.len() > MAX_IMPORTED_CONNECTIONS {
        return Err(
            format!("This file has more than {MAX_IMPORTED_CONNECTIONS} connections.").into(),
        );
    }
    Ok(plan)
}

fn read_file(
    file: &Path,
    password: &str,
    locations: &ImportLocations,
) -> Result<ImportPlan, ImportFailure> {
    let bytes = contents(file)?;
    if sealed_export::is_sealed(&bytes) {
        let mut plan = tableplus::read_export(&sealed_export::opened(&bytes, password)?)?;
        plan.locked = true;
        return Ok(plan);
    }
    let start = bytes.trim_ascii_start();
    if start.starts_with(b"bplist") {
        return Ok(tableplus::read(&bytes, file)?);
    }
    if start.starts_with(b"{") {
        return Ok(dbeaver::read(&bytes, file)?);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| UNKNOWN_FILE)?;
    if text.contains("<plist") {
        Ok(tableplus::read(&bytes, file)?)
    } else if start.starts_with(b"[") {
        tableplus::read_export(&bytes)
    } else if text.contains("<data-source") {
        Ok(datagrip::read(text, file, locations)?)
    } else {
        Err(UNKNOWN_FILE.into())
    }
}

const LATER: &str = "entered after the import";
const UNKNOWN_FILE: &str = "This is not a connection file from TablePlus, DBeaver or DataGrip.";

fn contents(file: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let name = file
        .file_name()
        .map_or_else(|| "the file".into(), |name| name.to_string_lossy());
    let failed = |error: std::io::Error| format!("Could not read {name}: {error}.");
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .map_err(failed)?
        .take(MAX_IMPORT_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if u64::try_from(bytes.len()).is_ok_and(|size| size > MAX_IMPORT_FILE_BYTES) {
        return Err(format!("{name} is larger than 16 MB."));
    }
    Ok(bytes)
}

fn optional_contents(file: &Path) -> Result<Option<Vec<u8>>, String> {
    match file.try_exists() {
        Ok(false) => Ok(None),
        _ => contents(file).map(Some),
    }
}

fn connection_file_in(folder: &Path) -> Option<PathBuf> {
    [
        "data-sources.json",
        ".dbeaver/data-sources.json",
        "General/.dbeaver/data-sources.json",
        "workspace6/General/.dbeaver/data-sources.json",
        "dataSources.xml",
        ".idea/dataSources.xml",
        "options/dataSources.xml",
        "Connections.plist",
        "Data/Connections.plist",
    ]
    .iter()
    .map(|name| folder.join(name))
    .find(|file| file.is_file())
}

fn driver_named(text: &str) -> Option<&'static str> {
    const NAMES: [(&str, &str); 18] = [
        ("mariadb", "mariadb"),
        ("mysql", "mysql"),
        ("postgres", "postgres"),
        ("cockroach", "postgres"),
        ("redshift", "postgres"),
        ("timescale", "postgres"),
        ("sqlserver", "sqlserver"),
        ("sql server", "sqlserver"),
        ("mssql", "sqlserver"),
        ("oracle", "oracle"),
        ("clickhouse", "clickhouse"),
        ("sqlite", "sqlite"),
        ("duckdb", "duckdb"),
        ("mongo", "mongodb"),
        ("scylla", "scylladb"),
        ("elastic", "elasticsearch"),
        ("dynamo", "dynamodb"),
        ("influx", "influxdb"),
    ];
    let text = text.to_lowercase();
    if text.contains("sybase") {
        return None;
    }
    NAMES
        .iter()
        .find(|(name, _)| text.contains(name))
        .map(|(_, driver)| *driver)
        .or_else(|| {
            NosqlEngine::ALL
                .into_iter()
                .map(|engine| engine.traits().id)
                .find(|id| text.contains(id))
        })
}

fn unsupported(driver: &str) -> String {
    if driver.trim().is_empty() {
        "The file does not give the database type.".into()
    } else {
        format!("ChoscorDB cannot open {driver} connections.")
    }
}

fn checked(name: &str, mut connection: ImportedConnection) -> Result<ImportedConnection, String> {
    let details = &mut connection.details;
    let form = driver_form(&details.draft.driver);
    if !form.server {
        if details.draft.path.trim().is_empty() {
            return Err("The connection has no database file.".into());
        }
        details.draft.user.clear();
        details.password.clear();
    }
    if !name.trim().is_empty() {
        details.draft.name = name.trim().into();
    }
    if form.server && !form.certificate_files {
        drop_certificates(details);
    }
    if form.server && !form.user_optional && details.draft.user.is_empty() {
        let user = usual_user(&details.draft.driver);
        details.draft.user = user.into();
        details.notes.push(if details.draft.driver == "dynamodb" {
            "Enter the access key ID as the user name.".into()
        } else {
            format!("The file has no user name. ChoscorDB uses {user}.")
        });
    }
    if details.draft.ssh_enabled
        && details.draft.ssh_user.is_empty()
        && let Some(user) = sources::login_name()
    {
        details.notes.push(format!(
            "The file has no SSH user name. ChoscorDB uses {user}."
        ));
        details.draft.ssh_user = user;
    }
    connection.details = finished(std::mem::take(details));
    let details = &mut connection.details;
    if details.draft.ssh_enabled
        && details.draft.ssh_authentication == "password"
        && details.ssh_secret.is_empty()
    {
        details
            .notes
            .push("Enter the SSH password after the import.".into());
    }
    connection.folder = folder_name(&connection.folder);
    let ssh = SecretDraft {
        text: LATER,
        modified: true,
    };
    let secrets = DraftSecrets {
        ssh,
        ..Default::default()
    };
    match field_error(&connection.details.draft, &secrets) {
        Some(error) => Err(error.message),
        None => Ok(connection),
    }
}

fn drop_certificates(details: &mut ConnectionDetails) {
    let draft = &mut details.draft;
    let files = [
        &mut draft.root_certificate,
        &mut draft.tls_client_identity,
        &mut draft.tls_client_key,
    ];
    if files.iter().all(|file| file.is_empty()) {
        return;
    }
    files.into_iter().for_each(String::clear);
    let note = certificate_files_unsupported(&draft.driver);
    details.notes.push(note.into());
}

fn usual_user(driver: &str) -> &'static str {
    match driver {
        "sqlserver" => "sa",
        "oracle" => "system",
        "dynamodb" => "access-key-id",
        _ => "postgres",
    }
}

fn folder_name(name: &str) -> String {
    let mut clean: String = name
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    while clean.len() > MAX_PROFILE_FOLDER_NAME_BYTES {
        clean.pop();
    }
    clean.trim().to_owned()
}

pub fn same_target(left: &ProfileDraft, right: &ProfileDraft) -> bool {
    if left.driver != right.driver {
        return false;
    }
    if !driver_form(&left.driver).server {
        return left.path == right.path;
    }
    left.host.eq_ignore_ascii_case(&right.host)
        && left.port == right.port
        && left.database == right.database
        && left.user == right.user
        && left.ssh_enabled == right.ssh_enabled
        && (!left.ssh_enabled || left.ssh_host.eq_ignore_ascii_case(&right.ssh_host))
}

fn environment_named(text: &str) -> ConnectionEnvironment {
    match text.trim().to_lowercase().as_str() {
        "prod" | "production" => ConnectionEnvironment::Production,
        "staging" | "stage" => ConnectionEnvironment::Staging,
        "test" | "testing" => ConnectionEnvironment::Testing,
        "dev" | "development" => ConnectionEnvironment::Development,
        "local" => ConnectionEnvironment::Local,
        _ => ConnectionEnvironment::default(),
    }
}
