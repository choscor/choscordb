use crate::profile_draft::{ProfileDraft, driver_form, with_defaults};
use choscordb_driver_api::NosqlEngine;
use percent_encoding::percent_decode_str;

pub const MAX_CONNECTION_URL_BYTES: usize = 16 * 1024;

const SCHEMES: [(&str, &str); 20] = [
    ("postgres", "postgres"),
    ("postgresql", "postgres"),
    ("cockroachdb", "postgres"),
    ("redshift", "postgres"),
    ("mysql", "mysql"),
    ("mysql2", "mysql"),
    ("mariadb", "mariadb"),
    ("oracle", "oracle"),
    ("sqlserver", "sqlserver"),
    ("mssql", "sqlserver"),
    ("clickhouse", "clickhouse"),
    ("ch", "clickhouse"),
    ("sqlite", "sqlite"),
    ("sqlite3", "sqlite"),
    ("duckdb", "duckdb"),
    ("mongo", "mongodb"),
    ("cql", "cassandra"),
    ("es", "elasticsearch"),
    ("influxdb2", "influxdb"),
    ("arrow-flight-sql", "influxdb"),
];
const ENCRYPTED_SCHEMES: [(&str, NosqlEngine); 2] = [
    ("rediss", NosqlEngine::Redis),
    ("valkeys", NosqlEngine::Valkey),
];
const TRUST_OPTIONS: [&str; 3] = [
    "trustservercertificate",
    "tlsinsecure",
    "tlsallowinvalidcertificates",
];
const TLS_STRENGTH: [&str; 5] = ["disable", "prefer", "require", "verify_ca", "verify_full"];
const CLICKHOUSE_NATIVE_PORTS: [u16; 2] = [9000, 9440];
const SILENT_OPTIONS: [&str; 9] = [
    "trustservercertificate",
    "tlsinsecure",
    "tlsallowinvalidcertificates",
    "statuscolor",
    "enviroment",
    "environment",
    "lazyload",
    "tlsmode",
    "safemodelevel",
];

const NOT_A_URL: &str = "Start the URL with the database type, such as postgresql://localhost/app.";
const NOT_AN_ADDRESS: &str =
    "The address is not valid. In a username or password, write @ as %40 and / as %2F.";
const MANY_HOSTS: &str = "The URL has more than one host. Keep only the host to connect to.";
const SRV_ADDRESS: &str = "ChoscorDB cannot look up an SRV address such as the one of MongoDB Atlas. Use the host and port of one server.";
const CLOUD_LOGIN: &str = "ChoscorDB cannot sign in to Redshift with AWS IAM.";
const NO_FILE: &str = "The URL has no database file.";

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ConnectionDetails {
    pub draft: ProfileDraft,
    pub password: String,
    pub ssh_secret: String,
    pub notes: Vec<String>,
}

impl std::fmt::Debug for ConnectionDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConnectionDetails([REDACTED])")
    }
}

pub fn driver_for_scheme(scheme: &str) -> Option<&'static str> {
    SCHEMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(scheme))
        .map(|(_, driver)| *driver)
        .or_else(|| {
            let scheme = scheme.to_ascii_lowercase();
            NosqlEngine::from_id(&scheme)
                .or_else(|| encrypted_engine(&scheme))
                .map(|engine| engine.traits().id)
        })
}

fn encrypted_engine(scheme: &str) -> Option<NosqlEngine> {
    ENCRYPTED_SCHEMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(scheme))
        .map(|(_, engine)| *engine)
}

pub fn looks_like_connection_url(text: &str) -> bool {
    let text = unquoted(text);
    strip_prefix_ignore_case(text, "jdbc:").is_some()
        || text.split_once("://").is_some_and(|(scheme, _)| {
            !scheme.is_empty()
                && scheme
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
        })
}

fn unquoted(text: &str) -> &str {
    let text = text.trim();
    ['"', '\'', '`']
        .iter()
        .find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote))
        .unwrap_or(text)
        .trim()
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.split_at_checked(prefix.len())
        .filter(|(start, _)| start.eq_ignore_ascii_case(prefix))
        .map(|(_, rest)| rest)
}

fn decoded(text: &str) -> Result<String, String> {
    percent_decode_str(text)
        .decode_utf8()
        .map(|text| text.into_owned())
        .map_err(|_| NOT_AN_ADDRESS.into())
}

pub fn parse_connection_url(text: &str) -> Result<ConnectionDetails, String> {
    let text = unquoted(text);
    if text.len() > MAX_CONNECTION_URL_BYTES || text.chars().any(char::is_control) {
        return Err(NOT_A_URL.into());
    }
    let jdbc = strip_prefix_ignore_case(text, "jdbc:");
    let (scheme, rest) = jdbc.unwrap_or(text).split_once(':').ok_or(NOT_A_URL)?;
    let (scheme, tunnel) = scheme
        .len()
        .checked_sub(4)
        .and_then(|end| scheme.split_at_checked(end))
        .filter(|(_, tail)| tail.eq_ignore_ascii_case("+ssh"))
        .map_or((scheme, false), |(start, _)| (start, true));
    if scheme.eq_ignore_ascii_case("mongodb+srv") {
        return Err(SRV_ADDRESS.into());
    }
    if let Some(rest) = jdbc.and_then(|url| strip_prefix_ignore_case(url, "jtds:sqlserver://")) {
        return jtds_url(rest);
    }
    let Some(driver) = driver_for_scheme(scheme) else {
        return Err(
            if scheme.is_empty() || scheme.contains(['/', '@', ' ', '.']) {
                NOT_A_URL.into()
            } else {
                format!("ChoscorDB cannot open {scheme} connections.")
            },
        );
    };
    let mut details = ConnectionDetails::default();
    details.draft.driver = driver.into();
    if encrypted_engine(scheme).is_some() {
        set_tls(&mut details.draft, "verify_full");
    }
    if driver_form(driver).server {
        if jdbc.is_some() && driver == "sqlserver" {
            sql_server_jdbc(&mut details, rest)?;
        } else if jdbc.is_some() && driver == "oracle" {
            oracle_jdbc(&mut details, rest)?;
        } else if jdbc.is_some() {
            jdbc_url(&mut details, scheme, rest)?;
        } else {
            server_url(
                &mut details,
                rest.strip_prefix("//").ok_or(NOT_A_URL)?,
                tunnel,
            )?;
        }
    } else {
        file_url(&mut details, rest)?;
    }
    Ok(finished(details))
}

pub fn fill_draft(current: &ProfileDraft, filled: ProfileDraft) -> ProfileDraft {
    let mut draft = filled;
    draft.id.clone_from(&current.id);
    if !current.name.trim().is_empty() {
        draft.name.clone_from(&current.name);
    }
    if !draft.ssh_enabled && driver_form(&draft.driver).server {
        draft.ssh_enabled = current.ssh_enabled;
        draft.ssh_host.clone_from(&current.ssh_host);
        draft.ssh_port = current.ssh_port;
        draft.ssh_user.clone_from(&current.ssh_user);
        draft
            .ssh_authentication
            .clone_from(&current.ssh_authentication);
        draft
            .ssh_identity_source
            .clone_from(&current.ssh_identity_source);
        draft
            .ssh_identity_file
            .clone_from(&current.ssh_identity_file);
        draft
            .ssh_credential_ref
            .clone_from(&current.ssh_credential_ref);
        draft
            .ssh_private_key_ref
            .clone_from(&current.ssh_private_key_ref);
    }
    with_defaults(draft)
}

pub(crate) fn finished(mut details: ConnectionDetails) -> ConnectionDetails {
    details.draft = with_defaults(details.draft);
    if CLICKHOUSE_NATIVE_PORTS.contains(&details.draft.port) && details.draft.driver == "clickhouse"
    {
        details.notes.push(format!(
            "Port {} is for the native protocol. ChoscorDB uses HTTP, usually on port 8123 or 8443.",
            details.draft.port
        ));
    }
    if details.draft.name.is_empty() {
        details.draft.name = suggested_name(&details.draft);
    }
    details
}

fn suggested_name(draft: &ProfileDraft) -> String {
    if !driver_form(&draft.driver).server {
        return std::path::Path::new(&draft.path).file_name().map_or_else(
            || draft.path.clone(),
            |name| name.to_string_lossy().into_owned(),
        );
    }
    if draft.database.is_empty() {
        draft.host.clone()
    } else if draft.database.parse::<u32>().is_ok() {
        format!("Database {} on {}", draft.database, draft.host)
    } else {
        format!("{} on {}", draft.database, draft.host)
    }
}

fn file_url(details: &mut ConnectionDetails, rest: &str) -> Result<(), String> {
    let (location, query) = rest.split_once('?').unwrap_or((rest, ""));
    let location = location.strip_prefix("//").unwrap_or(location);
    details.draft.path = decoded(location)?;
    if details.draft.path.is_empty() {
        return Err(NO_FILE.into());
    }
    for (key, value) in pairs(query, '&')? {
        let read_only = matches!(
            (key.as_str(), value.as_str()),
            ("mode", "ro") | ("access_mode", "read_only" | "READ_ONLY") | ("open_mode", "1")
        );
        if read_only {
            details.draft.read_only = true;
        } else if key == "name" {
            details.draft.name = value;
        } else {
            ignored(details, &key);
        }
    }
    Ok(())
}

fn server_url(details: &mut ConnectionDetails, rest: &str, tunnel: bool) -> Result<(), String> {
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let rest = if tunnel {
        let (server, rest) = rest.split_once('/').ok_or(NOT_AN_ADDRESS)?;
        ssh_server(details, server)?;
        rest
    } else {
        rest
    };
    let (authority, database) = rest.split_once('/').unwrap_or((rest, ""));
    let address = match authority.rsplit_once('@') {
        Some((login, address)) => {
            let (user, password) = login.split_once(':').unwrap_or((login, ""));
            details.draft.user = decoded(user)?;
            details.password = decoded(password)?;
            address
        }
        None => authority,
    };
    (details.draft.host, details.draft.port) = host_and_port(address)?;
    details.draft.database = decoded(database.trim_end_matches('/'))?;
    options(details, pairs(query, '&')?);
    Ok(())
}

fn ssh_server(details: &mut ConnectionDetails, server: &str) -> Result<(), String> {
    let (login, address) = server.rsplit_once('@').unwrap_or(("", server));
    let (user, password) = login.split_once(':').unwrap_or((login, ""));
    let draft = &mut details.draft;
    draft.ssh_enabled = true;
    draft.ssh_user = decoded(user)?;
    (draft.ssh_host, draft.ssh_port) = host_and_port(address)?;
    details.ssh_secret = decoded(password)?;
    if !details.ssh_secret.is_empty() {
        draft.ssh_authentication = "password".into();
    }
    Ok(())
}

fn host_and_port(address: &str) -> Result<(String, u16), String> {
    if address.contains(',') {
        return Err(MANY_HOSTS.into());
    }
    let (host, port) = if let Some(rest) = address.strip_prefix('[') {
        let (host, rest) = rest.split_once(']').ok_or(NOT_AN_ADDRESS)?;
        (host, rest.strip_prefix(':').unwrap_or(rest))
    } else {
        address.split_once(':').unwrap_or((address, ""))
    };
    let port = match port {
        "" => 0,
        port => port
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or(NOT_AN_ADDRESS)?,
    };
    let host = decoded(host)?;
    if !host.is_empty() && !host.starts_with('/') && choscordb_driver_api::tcp_host(&host).is_err()
    {
        return Err(NOT_AN_ADDRESS.into());
    }
    Ok((host, port))
}

fn pairs(query: &str, separator: char) -> Result<Vec<(String, String)>, String> {
    query
        .split(separator)
        .filter(|pair| !pair.trim().is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            Ok((decoded(key.trim())?, decoded(value.trim())?))
        })
        .collect()
}

fn options(details: &mut ConnectionDetails, pairs: Vec<(String, String)>) {
    let trusts_server = pairs.iter().any(|(key, value)| {
        TRUST_OPTIONS.contains(&option_name(key).as_str()) && value.eq_ignore_ascii_case("true")
    });
    for (key, value) in pairs {
        option(details, &key, value);
    }
    let driver = details.draft.driver.as_str();
    let verifies = driver == "sqlserver" || NosqlEngine::from_id(driver).is_some();
    if verifies && details.draft.tls == "require" && !trusts_server {
        set_tls(&mut details.draft, "verify_full");
    }
}

fn option_name(key: &str) -> String {
    key.to_ascii_lowercase().replace(['-', '_'], "")
}

fn option(details: &mut ConnectionDetails, key: &str, value: String) {
    let name = option_name(key);
    let draft = &mut details.draft;
    match name.as_str() {
        "user" | "username" => draft.user = value,
        "password" => details.password = value,
        "name" => draft.name = value,
        "host" if value.starts_with('/') => draft.host = value,
        "servername" if draft.host.is_empty() => draft.host = value,
        "portnumber" => match value.parse() {
            Ok(port) => draft.port = port,
            Err(_) => ignored(details, key),
        },
        "instance" | "instancename" if draft.driver == "sqlserver" => named_instance(details),
        "region" if draft.driver == "dynamodb" => draft.database = value,
        "useencryption" if draft.driver == "influxdb" => {}
        "database" | "databasename" | "dbname" if draft.database.is_empty() => {
            draft.database = value;
        }
        "sslrootcert" | "sslca" | "servercertificate" | "tlscafile" => {
            draft.root_certificate = value
        }
        "sslcert" => draft.tls_client_identity = value,
        "sslkey" => draft.tls_client_key = value,
        "useprivatekey" if value == "true" => {
            draft.ssh_authentication = "public_key".into();
            details
                .notes
                .push("Choose the SSH private key file on the SSH tab.".into());
        }
        "sslmode" | "ssl" | "usessl" | "encrypt" | "tls" => match tls_mode(&value) {
            Some(mode) => set_tls(draft, mode),
            None => ignored(details, key),
        },
        "authsource" if value == "admin" || value == draft.database => {}
        _ if SILENT_OPTIONS.contains(&name.as_str()) => {}
        _ => ignored(details, key),
    }
}

fn ignored(details: &mut ConnectionDetails, key: &str) {
    details
        .notes
        .push(format!("ChoscorDB does not use the option {key}."));
}

pub(crate) fn tls_mode(value: &str) -> Option<&'static str> {
    Some(
        match value.to_ascii_lowercase().replace('-', "_").as_str() {
            "disable" | "disabled" | "false" | "0" | "none" | "no" => "disable",
            "allow" | "prefer" | "preferred" | "optional" => "prefer",
            "" | "require" | "required" | "true" | "1" | "trust" | "mandatory" => "require",
            "verify_ca" => "verify_ca",
            "verify_full" | "verify_identity" | "strict" => "verify_full",
            _ => return None,
        },
    )
}

pub(crate) fn set_tls(draft: &mut ProfileDraft, mode: &str) {
    let strength = |mode: &str| TLS_STRENGTH.iter().position(|name| *name == mode);
    let supported = driver_form(&draft.driver).tls_modes;
    draft.tls = if strength(mode) < strength("require") {
        mode.into()
    } else {
        supported
            .iter()
            .find(|choice| strength(choice.code) >= strength(mode))
            .map_or(mode, |choice| choice.code)
            .into()
    };
}

fn jdbc_url(details: &mut ConnectionDetails, scheme: &str, rest: &str) -> Result<(), String> {
    let driver = details.draft.driver.clone();
    let rest = match driver.as_str() {
        "redis" => rest.strip_prefix("cluster:").unwrap_or(rest),
        "postgres" if rest.starts_with("iam:") => return Err(CLOUD_LOGIN.into()),
        _ => rest,
    };
    let Some(mut address) = rest.strip_prefix("//") else {
        if driver != "postgres" {
            return Err(NOT_A_URL.into());
        }
        return server_url(details, &format!("/{rest}"), false);
    };
    let secure = strip_prefix_ignore_case(address, "https://");
    if let Some(inner) = secure.or_else(|| strip_prefix_ignore_case(address, "http://")) {
        address = inner;
    }
    server_url(details, address, false)?;
    let encrypts_first = scheme.eq_ignore_ascii_case("arrow-flight-sql")
        && !rest.to_ascii_lowercase().contains("useencryption=false");
    if secure.is_some() || encrypts_first {
        set_tls(&mut details.draft, "verify_full");
    }
    match driver.as_str() {
        "redis" if details.password.is_empty() => {
            details.password = std::mem::take(&mut details.draft.user);
        }
        "dynamodb" if details.draft.host.is_empty() => amazon_host(details),
        _ => {}
    }
    Ok(())
}

pub(crate) fn amazon_host(details: &mut ConnectionDetails) {
    let draft = &mut details.draft;
    if !draft.database.is_empty() {
        draft.host = format!("dynamodb.{}.amazonaws.com", draft.database);
        set_tls(draft, "verify_full");
    }
}

fn jtds_url(rest: &str) -> Result<ConnectionDetails, String> {
    let (address, properties) = rest.split_once(';').unwrap_or((rest, ""));
    let (address, database) = address.split_once('/').unwrap_or((address, ""));
    let mut details = ConnectionDetails::default();
    details.draft.driver = "sqlserver".into();
    (details.draft.host, details.draft.port) = host_and_port(address)?;
    details.draft.database = decoded(database)?;
    options(&mut details, pairs(properties, ';')?);
    Ok(finished(details))
}

fn sql_server_jdbc(details: &mut ConnectionDetails, rest: &str) -> Result<(), String> {
    let rest = rest.strip_prefix("//").ok_or(NOT_A_URL)?;
    let (address, properties) = rest.split_once(';').unwrap_or((rest, ""));
    let (address, instance) = address.split_once('\\').unwrap_or((address, ""));
    (details.draft.host, details.draft.port) = host_and_port(address)?;
    if !instance.is_empty() {
        named_instance(details);
    }
    options(details, pairs(properties, ';')?);
    Ok(())
}

fn named_instance(details: &mut ConnectionDetails) {
    details
        .notes
        .push("Enter the port of the SQL Server instance. ChoscorDB does not find it by the instance name.".into());
}

fn oracle_jdbc(details: &mut ConnectionDetails, rest: &str) -> Result<(), String> {
    let (_, target) = rest.split_once('@').ok_or(NOT_A_URL)?;
    if target.trim_start().starts_with('(') {
        return Err("ChoscorDB cannot read a TNS descriptor. Enter the host, the port and the service name.".into());
    }
    let (target, secure) = match strip_prefix_ignore_case(target, "tcps:") {
        Some(target) => (target, true),
        None => (target, false),
    };
    if let Some(target) = target.strip_prefix("//") {
        server_url(details, target, false)?;
    } else {
        let mut parts = target.splitn(3, ':');
        let host = parts.next().unwrap_or_default();
        let port = parts.next().unwrap_or_default();
        if let Some(sid) = parts.next() {
            (details.draft.host, details.draft.port) = host_and_port(&format!("{host}:{port}"))?;
            details.draft.database = decoded(sid)?;
            details.draft.connect_by = "sid".into();
        } else {
            server_url(details, target, false)?;
        }
    }
    if secure {
        set_tls(&mut details.draft, "verify_full");
    }
    Ok(())
}
