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
    pub root_certificate: String,
    pub tls_client_identity: String,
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

pub const CERTIFICATE_FILES_UNSUPPORTED: &str = "Oracle TLS uses the trust configuration of the Oracle Client. Remove the root certificate file and the client certificate file.";

const SERVER_DRIVERS: [&str; 4] = ["postgres", "mysql", "mariadb", "oracle"];

fn server(driver: &str) -> bool {
    SERVER_DRIVERS.contains(&driver)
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriverForm {
    pub server: bool,
    pub user_optional: bool,
    pub database_selects_server: bool,
    pub database_required: bool,
    pub certificate_files: bool,
    pub connect_by: &'static [ConnectByChoice],
}

pub fn driver_form(driver: &str) -> DriverForm {
    let mysql = matches!(driver, "mysql" | "mariadb");
    let oracle = driver == "oracle";
    DriverForm {
        server: server(driver),
        user_optional: mysql,
        database_selects_server: mysql,
        database_required: oracle,
        certificate_files: server(driver) && !oracle,
        connect_by: if oracle { &ORACLE_CONNECT_BY } else { &[] },
    }
}

pub fn default_port(driver: &str) -> u16 {
    match driver {
        "postgres" => 5432,
        "mysql" | "mariadb" => 3306,
        "oracle" => 1521,
        _ => 0,
    }
}

pub fn port_for_driver(port: u16, driver: &str) -> u16 {
    let standard = default_port(driver);
    let default_elsewhere = SERVER_DRIVERS
        .iter()
        .any(|other| default_port(other) == port);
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
        draft.host = "localhost".into();
    }
    if draft.port == 0 {
        draft.port = match default_port(&draft.driver) {
            0 => default_port("postgres"),
            port => port,
        };
    }
    draft.connect_by = connect_by_for(&draft.driver, draft.connect_by);
    if draft.tls.is_empty() {
        draft.tls = "prefer".into();
    }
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

pub fn field_error(draft: &ProfileDraft, secrets: &DraftSecrets<'_>) -> Option<DraftFieldError> {
    if draft.name.trim().is_empty() {
        return error(DraftField::Name, "Enter a connection name.");
    }
    if draft.name.len() > MAX_NAME_BYTES || draft.name.contains('\0') {
        return error(DraftField::Name, "Connection name is invalid or too long.");
    }
    if draft.driver == "sqlite" {
        if draft.path.trim().is_empty() {
            return error(DraftField::Path, "Enter a database file path or :memory:.");
        }
        if draft.path.len() > MAX_PATH_BYTES || draft.path.contains('\0') {
            return error(DraftField::Path, "Database path is invalid or too long.");
        }
        if draft.path.starts_with("file:")
            && choscordb_driver_api::validate_sqlite_uri(&draft.path, draft.read_only).is_err()
        {
            return error(DraftField::Path, "Enter a valid SQLite file URI.");
        }
        return None;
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
    let socket = draft.host.starts_with('/');
    if socket && draft.tls != "disable" && draft.tls != "prefer" {
        return error(
            DraftField::Host,
            "Unix sockets do not support required or verified TLS.",
        );
    }
    if socket && draft.ssh_enabled {
        return error(
            DraftField::SshEnabled,
            "Unix sockets cannot use an SSH tunnel.",
        );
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
        return error(DraftField::User, "Enter the database username.");
    }
    if form.server
        && !form.certificate_files
        && (!draft.root_certificate.is_empty() || !draft.tls_client_identity.is_empty())
    {
        return error(DraftField::Tls, CERTIFICATE_FILES_UNSUPPORTED);
    }
    if !draft.ssh_enabled {
        return None;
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
