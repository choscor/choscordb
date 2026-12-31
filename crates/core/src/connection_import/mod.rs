use crate::connection_url::{ConnectionDetails, finished};
use crate::profile_draft::{
    DraftSecrets, ProfileDraft, certificate_files_unsupported, driver_form, field_error,
};
use choscordb_driver_api::NosqlEngine;
use choscordb_storage::{ConnectionEnvironment, MAX_PROFILE_FOLDER_NAME_BYTES};
use std::path::{Path, PathBuf};

mod datagrip;
mod dbeaver;
mod sources;
mod tableplus;
mod xml;

pub use sources::{ImportLocations, ImportSource, import_sources};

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
}

impl ImportPlan {
    fn new(app: ImportApp) -> Self {
        Self {
            app,
            connections: Vec::new(),
            skipped: Vec::new(),
            notes: Vec::new(),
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

    pub fn has_passwords(&self) -> bool {
        self.connections.iter().any(|connection| {
            !connection.details.password.is_empty() || !connection.details.ssh_secret.is_empty()
        })
    }
}

pub fn read_import(path: &Path) -> Result<ImportPlan, String> {
    let file = if path.is_dir() {
        connection_file_in(path).ok_or_else(|| {
            "This folder has no connections from TablePlus, DBeaver or DataGrip.".to_owned()
        })?
    } else {
        path.to_owned()
    };
    let plan = read_file(&file)?;
    if plan.connections.is_empty() && plan.skipped.is_empty() {
        return Err("This file has no connections.".into());
    }
    if plan.connections.len() + plan.skipped.len() > MAX_IMPORTED_CONNECTIONS {
        return Err(format!(
            "This file has more than {MAX_IMPORTED_CONNECTIONS} connections."
        ));
    }
    Ok(plan)
}

fn read_file(file: &Path) -> Result<ImportPlan, String> {
    let bytes = contents(file)?;
    let start = bytes.trim_ascii_start();
    if start.starts_with(b"bplist") {
        return tableplus::read(&bytes, file);
    }
    if start.starts_with(b"{") {
        return dbeaver::read(&bytes, file);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| unknown_file(file))?;
    if text.contains("<plist") {
        tableplus::read(&bytes, file)
    } else if text.contains("<data-source") {
        datagrip::read(text, file)
    } else {
        Err(unknown_file(file))
    }
}

fn unknown_file(file: &Path) -> String {
    if file
        .extension()
        .is_some_and(|extension| extension == "tableplusconnection")
    {
        return "TablePlus encrypts this file. Import the connections from the TablePlus data folder, or use Copy as URL in TablePlus and then Fill from URL.".into();
    }
    "This is not a connection file from TablePlus, DBeaver or DataGrip.".into()
}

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
    const NAMES: [(&str, &str); 14] = [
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
    if !form.server && details.draft.path.trim().is_empty() {
        return Err("The connection has no database file.".into());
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
        details
            .notes
            .push(format!("The file has no user name. ChoscorDB uses {user}."));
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
    connection.folder = folder_name(&connection.folder);
    match field_error(&connection.details.draft, &DraftSecrets::default()) {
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
