use choscordb_driver_api::{NosqlEngine, NosqlTraits, SignInLabels};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileDraft {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub path: String,
    pub read_only: bool,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub connect_by: String,
    pub user: String,
    pub tls: String,
    pub tls_enabled: bool,
    pub root_certificate: String,
    pub tls_client_identity: String,
    pub tls_client_key: String,
    pub credential_ref: String,
    pub tls_credential_ref: String,
    pub proxy_options: String,
    pub proxy_credential_ref: String,
    pub ssh_enabled: bool,
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    pub ssh_authentication: String,
    pub ssh_identity_source: String,
    pub ssh_identity_file: String,
    pub ssh_credential_ref: String,
    pub ssh_private_key_ref: String,
    pub has_ssh_hop_credentials: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SecretDraft<'a> {
    pub text: &'a str,
    pub modified: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DraftSecrets<'a> {
    pub database: SecretDraft<'a>,
    pub ssh: SecretDraft<'a>,
    pub tls: SecretDraft<'a>,
    pub ssh_private_key: SecretDraft<'a>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SecretUse {
    pub database: bool,
    pub ssh: bool,
    pub tls: bool,
    pub ssh_private_key: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftAction {
    Keep,
    Replace,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftField {
    Name,
    Path,
    Host,
    ConnectBy,
    Database,
    User,
    Password,
    Tls,
    TlsClientIdentity,
    SshEnabled,
    SshHost,
    SshUser,
    SshIdentityFile,
    SshSecret,
    TlsSecret,
    SshPrivateKey,
}

impl DraftField {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Path => "path",
            Self::Host => "host",
            Self::ConnectBy => "connect_by",
            Self::Database => "database",
            Self::User => "user",
            Self::Password => "password",
            Self::Tls => "tls",
            Self::TlsClientIdentity => "tls_client_identity",
            Self::SshEnabled => "ssh_enabled",
            Self::SshHost => "ssh_host",
            Self::SshUser => "ssh_user",
            Self::SshIdentityFile => "ssh_identity_file",
            Self::SshSecret => "ssh_secret",
            Self::TlsSecret => "tls_secret",
            Self::SshPrivateKey => "ssh_private_key",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFieldError {
    pub field: DraftField,
    pub message: String,
}

pub const MAX_FORM_SECRET_BYTES: usize = 16 * 1024;
pub fn private_key_text_error(text: &str) -> Option<&'static str> {
    (text.len() > choscordb_credentials::MAX_SECRET_BYTES || text.contains('\0'))
        .then_some("Private keys must be at most 64 KiB and contain no NUL characters.")
}
const MAX_NAME_BYTES: usize = 1024;
const MAX_PATH_BYTES: usize = 16 * 1024;

const ORACLE_CERTIFICATE_FILES_UNSUPPORTED: &str = "Oracle TLS uses the trust configuration of the Oracle Client. Remove the root certificate file and the client certificate file.";

const ORACLE_TLS_NOTE: &str = "Oracle Client checks the certificate with its own wallet or the system certificates, so there are no certificate files to choose here.";
pub fn certificate_files_unsupported(driver: &str) -> &'static str {
    if driver == "sqlserver" {
        choscordb_driver_api::SQL_SERVER_CERTIFICATE_FILES_UNSUPPORTED
    } else {
        ORACLE_CERTIFICATE_FILES_UNSUPPORTED
    }
}

const SQL_SERVER_TLS_NOTE: &str = "Full verification uses the system certificates, so there are no certificate files to choose here.";
const OPPORTUNISTIC_TLS: &str = "prefer";

const CLICKHOUSE_TLS_NOTE: &str = "The HTTPS port is usually 8443. The HTTP port is usually 8123.";
const CLICKHOUSE_USER: &str = "default";
const SQL_SERVER_DRIVERS: [&str; 6] = [
    "postgres",
    "mysql",
    "mariadb",
    "oracle",
    "sqlserver",
    "clickhouse",
];
const SOCKET_DRIVERS: [&str; 3] = ["postgres", "mysql", "mariadb"];

fn nosql(driver: &str) -> Option<NosqlTraits> {
    NosqlEngine::from_id(driver).map(NosqlEngine::traits)
}

fn server_drivers() -> impl Iterator<Item = &'static str> {
    SQL_SERVER_DRIVERS.into_iter().chain(
        NosqlEngine::ALL
            .into_iter()
            .map(|engine| engine.traits().id),
    )
}

fn server(driver: &str) -> bool {
    server_drivers().any(|other| other == driver)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectByChoice {
    pub code: &'static str,
    pub label: &'static str,
}

pub const ORACLE_CONNECT_BY: [ConnectByChoice; 2] = [
    ConnectByChoice {
        code: "service_name",
        label: "Service name",
    },
    ConnectByChoice {
        code: "sid",
        label: "SID",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlsModeChoice {
    pub code: &'static str,
    pub label: &'static str,
    pub badge: &'static str,
    pub help: &'static str,
    pub checks_certificate: bool,
    pub checks_host: bool,
}

pub const TLS_MODES: [TlsModeChoice; 3] = [
    TlsModeChoice {
        code: "require",
        label: "Require",
        badge: "Server not checked",
        help: "Always encrypts. The server certificate is not checked, so an impostor server can go unnoticed.",
        checks_certificate: false,
        checks_host: false,
    },
    TlsModeChoice {
        code: "verify_ca",
        label: "Verify CA",
        badge: "Host name not checked",
        help: "Always encrypts. A trusted authority must sign the server certificate. The host name in it is not checked.",
        checks_certificate: true,
        checks_host: false,
    },
    TlsModeChoice {
        code: "verify_full",
        label: "Full verification",
        badge: "Strongest protection",
        help: "Always encrypts. A trusted authority must sign the server certificate, and it must match the host name.",
        checks_certificate: true,
        checks_host: true,
    },
];

const SQL_SERVER_TLS_MODES: [TlsModeChoice; 2] = [TLS_MODES[0], TLS_MODES[2]];

fn tls_modes(driver: &str) -> &'static [TlsModeChoice] {
    if driver == "oracle" {
        &TLS_MODES[1..]
    } else if driver == "sqlserver" {
        &SQL_SERVER_TLS_MODES
    } else if server(driver) {
        &TLS_MODES
    } else {
        &[]
    }
}

fn requires_tls(code: &str) -> bool {
    TLS_MODES.iter().any(|mode| mode.code == code)
}

pub fn tls_off_help(driver: &str, code: &str) -> &'static str {
    if driver == "oracle" || code == "disable" {
        "The connection is not encrypted."
    } else if driver == "sqlserver" {
        "The login is encrypted. Queries and results are encrypted only if the server requires it."
    } else {
        "SSL is used only if the server offers it, so the connection can be unencrypted."
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriverForm {
    pub server: bool,
    pub file_example: &'static str,
    pub user_optional: bool,
    pub database_required: bool,
    pub sign_in: SignInLabels,
    pub database_help: &'static str,
    pub certificate_files: bool,
    pub connect_by: &'static [ConnectByChoice],
    pub tls_modes: &'static [TlsModeChoice],
    pub tls_note: &'static str,
}

pub fn driver_form(driver: &str) -> DriverForm {
    let mysql = matches!(driver, "mysql" | "mariadb");
    let oracle = driver == "oracle";
    let sql_server = driver == "sqlserver";
    let clickhouse = driver == "clickhouse";
    let nosql = nosql(driver);
    DriverForm {
        server: server(driver),
        file_example: match driver {
            "sqlite" => "/path/to/database.sqlite",
            "duckdb" => "/path/to/database.duckdb",
            _ => "",
        },
        user_optional: mysql || clickhouse || nosql.is_some_and(|traits| traits.user_optional),
        database_required: oracle,
        sign_in: nosql.map_or(SignInLabels::USUAL, |traits| traits.sign_in),
        database_help: match driver {
            "mysql" | "mariadb" => "If empty, the connection opens no database.",
            "postgres" => "If empty, the database name is the username.",
            "sqlserver" => "If empty, the connection opens the master database.",
            "clickhouse" => "If empty, the connection opens the default database.",
            _ => nosql.map_or("", |traits| traits.database_help),
        },
        certificate_files: server(driver) && !oracle && !sql_server,
        connect_by: if oracle { &ORACLE_CONNECT_BY } else { &[] },
        tls_modes: tls_modes(driver),
        tls_note: if oracle {
            ORACLE_TLS_NOTE
        } else if sql_server {
            SQL_SERVER_TLS_NOTE
        } else if clickhouse {
            CLICKHOUSE_TLS_NOTE
        } else {
            nosql.map_or("", |traits| traits.tls_note)
        },
    }
}

pub fn default_port(driver: &str) -> u16 {
    match driver {
        "postgres" => 5432,
        "mysql" | "mariadb" => 3306,
        "oracle" => 1521,
        "sqlserver" => 1433,
        "clickhouse" => 8123,
        _ => nosql(driver).map_or(0, |traits| traits.port),
    }
}

const LOCAL_HOST: &str = "localhost";

pub fn default_host(driver: &str) -> &'static str {
    nosql(driver)
        .and_then(|traits| traits.host)
        .unwrap_or(LOCAL_HOST)
}

pub fn host_for_driver(host: &str, driver: &str) -> String {
    let default_elsewhere = server_drivers().any(|other| default_host(other) == host);
    if default_elsewhere {
        default_host(driver).into()
    } else {
        host.into()
    }
}

pub fn port_for_driver(port: u16, driver: &str) -> u16 {
    let standard = default_port(driver);
    let default_elsewhere = server_drivers().any(|other| default_port(other) == port);
    if standard != 0 && default_elsewhere {
        standard
    } else {
        port
    }
}

fn connect_by_for(driver: &str, connect_by: String) -> String {
    let choices = driver_form(driver).connect_by;
    match choices.first() {
        None => String::new(),
        Some(first) if connect_by.is_empty() => first.code.into(),
        Some(_) => connect_by,
    }
}

pub fn with_defaults(mut draft: ProfileDraft) -> ProfileDraft {
    if draft.id.is_empty() {
        draft.id = uuid::Uuid::new_v4().to_string();
    }
    if draft.driver.is_empty() {
        draft.driver = "sqlite".into();
    }
    if draft.host.is_empty() {
        draft.host = default_host(&draft.driver).into();
    }
    if draft.port == 0 {
        draft.port = match default_port(&draft.driver) {
            0 => default_port("postgres"),
            port => port,
        };
    }
    if draft.user.is_empty() && draft.driver == "clickhouse" {
        draft.user = CLICKHOUSE_USER.into();
    }
    draft.connect_by = connect_by_for(&draft.driver, draft.connect_by);
    if draft.tls.is_empty() {
        draft.tls = OPPORTUNISTIC_TLS.into();
    }
    draft.tls_enabled = requires_tls(&draft.tls);
    if draft.ssh_port == 0 {
        draft.ssh_port = 22;
    }
    if draft.ssh_authentication.is_empty() {
        draft.ssh_authentication = if draft.ssh_identity_file.is_empty() {
            "agent".into()
        } else {
            "public_key".into()
        };
    }
    if draft.ssh_identity_source.is_empty() {
        draft.ssh_identity_source = "file".into();
    }
    draft
}

fn normalize_tls(original: &ProfileDraft, edited: &mut ProfileDraft) {
    let form = driver_form(&edited.driver);
    if edited.tls_enabled {
        if !form.tls_modes.iter().any(|mode| mode.code == edited.tls)
            && let Some(first) = form.tls_modes.first()
        {
            edited.tls = first.code.into();
        }
    } else if original.tls.is_empty() || requires_tls(&original.tls) {
        edited.tls = OPPORTUNISTIC_TLS.into();
        clear_tls_files(edited);
    } else {
        edited.tls.clone_from(&original.tls);
        edited
            .root_certificate
            .clone_from(&original.root_certificate);
        edited
            .tls_client_identity
            .clone_from(&original.tls_client_identity);
        edited.tls_client_key.clone_from(&original.tls_client_key);
    }
    if !form.certificate_files {
        clear_tls_files(edited);
    }
    if edited.tls_client_identity.is_empty()
        || edited.tls_client_identity != original.tls_client_identity
        || edited.tls_client_key != original.tls_client_key
    {
        edited.tls_credential_ref.clear();
    }
}

fn clear_tls_files(draft: &mut ProfileDraft) {
    draft.root_certificate.clear();
    draft.tls_client_identity.clear();
    draft.tls_client_key.clear();
}

pub fn normalize(
    original: &ProfileDraft,
    mut edited: ProfileDraft,
    secrets: &DraftSecrets<'_>,
) -> ProfileDraft {
    if edited.id.is_empty() {
        edited.id = uuid::Uuid::new_v4().to_string();
    }
    edited.ssh_enabled = server(&edited.driver) && edited.ssh_enabled;
    edited.connect_by = connect_by_for(&edited.driver, edited.connect_by);
    normalize_tls(original, &mut edited);
    if secrets.database.modified && secrets.database.text.is_empty() {
        edited.credential_ref.clear();
    }
    let public_key = edited.ssh_authentication == "public_key";
    if edited.ssh_authentication != original.ssh_authentication
        || (public_key && edited.ssh_identity_file != original.ssh_identity_file)
    {
        edited.ssh_credential_ref.clear();
    }
    if !public_key {
        edited.ssh_identity_source = "file".into();
    }
    if !public_key || edited.ssh_identity_source != "file" {
        edited.ssh_identity_file.clear();
    }
    if !edited.ssh_enabled
        || !public_key
        || edited.ssh_identity_source != "inline"
        || edited.ssh_authentication != original.ssh_authentication
        || edited.ssh_identity_source != original.ssh_identity_source
    {
        edited.ssh_private_key_ref.clear();
    }
    edited.proxy_options.clear();
    edited.proxy_credential_ref.clear();
    edited
}

pub fn secret_use(draft: &ProfileDraft) -> SecretUse {
    let ssh = server(&draft.driver) && draft.ssh_enabled;
    let public_key = draft.ssh_authentication == "public_key";
    SecretUse {
        database: server(&draft.driver),
        ssh: ssh && draft.ssh_authentication != "agent",
        tls: server(&draft.driver) && !draft.tls_client_identity.is_empty(),
        ssh_private_key: ssh && public_key && draft.ssh_identity_source == "inline",
    }
}

pub fn held_secrets<'a>(
    draft: &ProfileDraft,
    save_credentials: bool,
    secrets: &DraftSecrets<'a>,
) -> Option<DraftSecrets<'a>> {
    if save_credentials {
        return None;
    }
    let used = secret_use(draft);
    let held = |applies: bool, secret: SecretDraft<'a>| {
        if applies {
            secret
        } else {
            SecretDraft::default()
        }
    };
    Some(DraftSecrets {
        database: held(used.database, secrets.database),
        ssh: held(used.ssh, secrets.ssh),
        tls: held(used.tls, secrets.tls),
        ssh_private_key: held(used.ssh_private_key, secrets.ssh_private_key),
    })
}

pub fn saved_action(
    applies: bool,
    save_credentials: bool,
    secret: SecretDraft<'_>,
    has_saved: bool,
) -> DraftAction {
    if !applies || !save_credentials {
        DraftAction::Clear
    } else if secret.modified || !secret.text.is_empty() {
        if secret.text.is_empty() {
            DraftAction::Clear
        } else {
            DraftAction::Replace
        }
    } else if has_saved {
        DraftAction::Keep
    } else {
        DraftAction::Clear
    }
}

pub fn database_secret_present(applies: bool, secret: SecretDraft<'_>) -> bool {
    applies && !secret.text.is_empty()
}

pub fn secret_present(applies: bool, secret: SecretDraft<'_>) -> bool {
    applies && (secret.modified || !secret.text.is_empty())
}

pub fn duplicate_identity(name: &str) -> (String, String) {
    (uuid::Uuid::new_v4().to_string(), format!("{name} copy"))
}

pub fn has_saved_credentials(draft: &ProfileDraft) -> bool {
    !draft.credential_ref.is_empty()
        || !draft.ssh_credential_ref.is_empty()
        || !draft.ssh_private_key_ref.is_empty()
        || !draft.tls_credential_ref.is_empty()
        || !draft.proxy_credential_ref.is_empty()
        || draft.has_ssh_hop_credentials
}

fn error(field: DraftField, message: &str) -> Option<DraftFieldError> {
    Some(DraftFieldError {
        field,
        message: message.into(),
    })
}

fn lower_first(label: &str) -> String {
    let mut letters = label.chars();
    letters
        .next()
        .map(|first| first.to_lowercase().chain(letters).collect())
        .unwrap_or_default()
}

fn file_path_error(draft: &ProfileDraft) -> Option<DraftFieldError> {
    if draft.path.trim().is_empty() {
        return error(DraftField::Path, "Enter a database file path or :memory:.");
    }
    if draft.path.len() > MAX_PATH_BYTES || draft.path.contains('\0') {
        return error(DraftField::Path, "Database path is invalid or too long.");
    }
    if draft.driver == "sqlite"
        && draft.path.starts_with("file:")
        && choscordb_driver_api::validate_sqlite_uri(&draft.path, draft.read_only).is_err()
    {
        return error(DraftField::Path, "Enter a valid SQLite file URI.");
    }
    None
}

fn missing_user(sign_in: SignInLabels) -> String {
    if sign_in.user == SignInLabels::USUAL.user {
        "Enter the database username.".to_owned()
    } else {
        format!("Enter the {}.", lower_first(sign_in.user))
    }
}

pub fn field_error(draft: &ProfileDraft, secrets: &DraftSecrets<'_>) -> Option<DraftFieldError> {
    if draft.name.trim().is_empty() {
        return error(DraftField::Name, "Enter a connection name.");
    }
    if draft.name.len() > MAX_NAME_BYTES || draft.name.contains('\0') {
        return error(DraftField::Name, "Connection name is invalid or too long.");
    }
    if !driver_form(&draft.driver).file_example.is_empty() {
        return file_path_error(draft);
    }
    let used = secret_use(draft);
    for (applies, secret, field) in [
        (used.database, secrets.database, DraftField::Password),
        (used.ssh, secrets.ssh, DraftField::SshSecret),
        (used.tls, secrets.tls, DraftField::TlsSecret),
    ] {
        if applies && secret.text.len() > MAX_FORM_SECRET_BYTES {
            return error(field, "Credential exceeds the supported size.");
        }
    }
    let socket = draft.host.starts_with('/') && SOCKET_DRIVERS.contains(&draft.driver.as_str());
    if socket && draft.tls != "disable" && draft.tls != "prefer" {
        return error(
            DraftField::Host,
            "Unix sockets do not support SSL. Turn off Use SSL on the SSL tab.",
        );
    }
    if socket && draft.ssh_enabled {
        return error(
            DraftField::SshEnabled,
            "Unix sockets cannot use an SSH tunnel.",
        );
    }
    if draft.host.trim().is_empty() {
        return error(DraftField::Host, "Enter the host.");
    }
    if !socket && choscordb_driver_api::tcp_host(&draft.host).is_err() {
        return error(
            DraftField::Host,
            "Host must be a hostname or IPv4/IPv6 address. Enter the port separately; omit URLs and usernames.",
        );
    }
    let form = driver_form(&draft.driver);
    if !form.connect_by.is_empty() {
        if !form
            .connect_by
            .iter()
            .any(|choice| choice.code == draft.connect_by)
        {
            return error(
                DraftField::ConnectBy,
                "Choose to connect by service name or by SID.",
            );
        }
        if let Err(invalid) = choscordb_driver_api::OracleService::from_parts(
            &draft.connect_by,
            draft.database.clone(),
        ) {
            return error(DraftField::Database, &invalid.message);
        }
    }
    if form.server && !form.user_optional && draft.user.is_empty() {
        return error(DraftField::User, &missing_user(form.sign_in));
    }
    if form.server
        && !form.certificate_files
        && (!draft.root_certificate.is_empty() || !draft.tls_client_identity.is_empty())
    {
        return error(
            DraftField::Tls,
            certificate_files_unsupported(&draft.driver),
        );
    }
    if !draft.tls_client_key.is_empty() && draft.tls_client_identity.is_empty() {
        return error(
            DraftField::TlsClientIdentity,
            "Choose the client certificate file for this client key.",
        );
    }
    if draft.driver == "oracle"
        && draft.tls == "verify_full"
        && let Err(unsupported) = choscordb_driver_api::OracleService::validate_tls_route(
            &choscordb_driver_api::TlsMode::VerifyFull,
            draft.ssh_enabled || !draft.proxy_options.is_empty(),
        )
    {
        return error(DraftField::Tls, &unsupported.message);
    }
    if !draft.ssh_enabled {
        return None;
    }
    if draft.ssh_host.trim().is_empty() {
        return error(DraftField::SshHost, "Enter the SSH host.");
    }
    if choscordb_driver_api::tcp_host(&draft.ssh_host).is_err() {
        return error(
            DraftField::SshHost,
            "SSH host must be a hostname or IPv4/IPv6 address. Enter the SSH port separately; omit URLs and usernames.",
        );
    }
    if draft.ssh_user.is_empty() {
        return error(DraftField::SshUser, "Enter the SSH username.");
    }
    if draft.ssh_authentication == "public_key"
        && draft.ssh_identity_source == "file"
        && draft.ssh_identity_file.trim().is_empty()
    {
        return error(
            DraftField::SshIdentityFile,
            "Choose an SSH private key file.",
        );
    }
    if draft.ssh_authentication == "password"
        && secrets.ssh.text.is_empty()
        && draft.ssh_credential_ref.is_empty()
    {
        return error(DraftField::SshSecret, "Enter the SSH password.");
    }
    if used.ssh_private_key
        && let Some(message) = private_key_text_error(secrets.ssh_private_key.text)
    {
        return error(DraftField::SshPrivateKey, message);
    }
    None
}
