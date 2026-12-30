use super::{
    ImportApp, ImportPlan, ImportedConnection, driver_named, environment_named, optional_contents,
    unsupported,
};
use crate::connection_url::{parse_connection_url, set_tls, tls_mode};
use crate::profile_draft::driver_form;
use aes::Aes128;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use serde_json::{Map, Value};
use std::path::Path;

const DEFAULT_KEY: [u8; 16] = [
    0xba, 0xbb, 0x4a, 0x9f, 0x77, 0x4a, 0xb8, 0x53, 0xc9, 0x6c, 0x2d, 0x65, 0x3d, 0xfe, 0x54, 0x4a,
];
const UNREADABLE: &str = "DBeaver keeps the user names and passwords of this project with a master password. Enter them after the import.";

pub(super) fn read(bytes: &[u8], file: &Path) -> Result<ImportPlan, String> {
    let root: Value = serde_json::from_slice(bytes)
        .map_err(|_| "This DBeaver file is not complete JSON.".to_owned())?;
    let connections = root
        .get("connections")
        .and_then(Value::as_object)
        .ok_or("This JSON file has no DBeaver connections.")?;
    let mut plan = ImportPlan::new(ImportApp::DBeaver);
    let credentials = match credentials(&file.with_file_name("credentials-config.json")) {
        Ok(credentials) => credentials,
        Err(note) => {
            plan.notes.push(note);
            Value::Null
        }
    };
    for (id, connection) in connections {
        plan.add(
            text(connection, "name").to_owned(),
            read_connection(connection, credentials.get(id), &root),
        );
    }
    Ok(plan)
}

fn credentials(file: &Path) -> Result<Value, String> {
    let Some(bytes) = optional_contents(file)? else {
        return Ok(Value::Null);
    };
    let (iv, body) = bytes.split_first_chunk::<16>().ok_or(UNREADABLE)?;
    let mut body = body.to_vec();
    let plain = cbc::Decryptor::<Aes128>::new(&DEFAULT_KEY.into(), &(*iv).into())
        .decrypt_padded::<Pkcs7>(&mut body)
        .map_err(|_| UNREADABLE)?;
    serde_json::from_slice(plain).map_err(|_| UNREADABLE.into())
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn object<'a>(value: &'a Value, key: &str) -> Option<&'a Map<String, Value>> {
    value.get(key).and_then(Value::as_object)
}

fn enabled(value: &Value) -> bool {
    value.get("enabled").and_then(Value::as_bool) == Some(true)
}

fn property<'a>(handler: &'a Value, names: &[&str]) -> &'a str {
    let properties = handler.get("properties").unwrap_or(&Value::Null);
    names
        .iter()
        .map(|name| text(properties, name))
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

fn port(value: Option<&Value>) -> u16 {
    value
        .and_then(|port| match port {
            Value::String(port) => port.trim().parse().ok(),
            Value::Number(port) => port.as_u64().and_then(|port| port.try_into().ok()),
            _ => None,
        })
        .unwrap_or_default()
}

fn read_connection(
    value: &Value,
    credentials: Option<&Value>,
    root: &Value,
) -> Result<ImportedConnection, String> {
    let configuration = value.get("configuration").unwrap_or(&Value::Null);
    let (provider, driver) = (text(value, "provider"), text(value, "driver"));
    let url = text(configuration, "url");
    let known = driver_named(driver)
        .or_else(|| driver_named(provider).filter(|_| !driver.contains("sybase")));
    let mut connection = ImportedConnection::default();
    let by_url = text(configuration, "configurationType") == "URL"
        || (text(configuration, "host").is_empty() && text(configuration, "database").is_empty());
    if by_url && !url.is_empty() {
        connection.details = parse_connection_url(url)?;
        connection.details.draft.name.clear();
    } else {
        let draft = &mut connection.details.draft;
        draft.driver = known
            .ok_or_else(|| unsupported(product(provider, driver)))?
            .into();
        if driver_form(&draft.driver).server {
            draft.host = text(configuration, "host").into();
            draft.port = port(configuration.get("port"));
            draft.database = text(configuration, "database").into();
        } else {
            draft.path = text(configuration, "database").into();
        }
    }
    if let Some(kind) = object(configuration, "provider-properties")
        .and_then(|properties| properties.get("@dbeaver-sid-service@"))
        .and_then(Value::as_str)
    {
        connection.details.draft.connect_by = if kind.eq_ignore_ascii_case("sid") {
            "sid".into()
        } else {
            "service_name".into()
        };
    }
    connection.details.draft.read_only = value.get("read-only") == Some(&Value::Bool(true));
    connection.folder = text(value, "folder").replace('/', " / ");
    connection.environment = environment_named(environment(text(configuration, "type"), root));
    login(&mut connection, configuration, credentials);
    if let Some(handlers) = object(configuration, "handlers") {
        for (id, handler) in handlers.iter().filter(|(_, handler)| enabled(handler)) {
            read_handler(&mut connection, id, handler, credentials);
        }
    }
    Ok(connection)
}

fn product<'a>(provider: &'a str, driver: &'a str) -> &'a str {
    if matches!(provider, "" | "generic") || driver.contains("sybase") {
        driver
    } else {
        provider
    }
}

fn environment<'a>(kind: &'a str, root: &'a Value) -> &'a str {
    match kind {
        "prod" | "test" | "dev" | "" => kind,
        custom => root
            .get("connection-types")
            .and_then(|types| types.get(custom))
            .map_or("", |custom| text(custom, "name")),
    }
}

fn login(connection: &mut ImportedConnection, configuration: &Value, credentials: Option<&Value>) {
    let saved = credentials
        .and_then(|credentials| credentials.get("#connection"))
        .unwrap_or(&Value::Null);
    let details = &mut connection.details;
    for user in [text(configuration, "user"), text(saved, "user")] {
        if !user.is_empty() {
            details.draft.user = user.into();
        }
    }
    for password in [text(configuration, "password"), text(saved, "password")] {
        if !password.is_empty() {
            details.password = password.into();
        }
    }
    let model = text(configuration, "auth-model");
    if !matches!(model, "" | "native") && !model.ends_with("_native") {
        details.notes.push(format!(
            "DBeaver signs in with {model}. ChoscorDB uses a user name and a password."
        ));
    }
}

fn read_handler(
    connection: &mut ImportedConnection,
    id: &str,
    handler: &Value,
    credentials: Option<&Value>,
) {
    let saved = credentials
        .and_then(|credentials| credentials.get(format!("network/{id}")))
        .unwrap_or(&Value::Null);
    if id == "ssh_tunnel" {
        read_tunnel(connection, handler, saved);
    } else if id.contains("ssl") {
        let draft = &mut connection.details.draft;
        let mode = property(handler, &["ssl.mode", "sslMode", "ssl.sslMode"]);
        set_tls(draft, tls_mode(mode).unwrap_or("require"));
        draft.root_certificate = property(handler, &["ssl.ca.cert", "sslRootCert"]).into();
        draft.tls_client_identity = property(handler, &["ssl.client.cert", "sslCert"]).into();
        draft.tls_client_key = property(handler, &["ssl.client.key", "sslKey"]).into();
    } else {
        connection.details.notes.push(format!(
            "ChoscorDB does not import the network setting {id}."
        ));
    }
}

fn read_tunnel(connection: &mut ImportedConnection, handler: &Value, saved: &Value) {
    let details = &mut connection.details;
    let draft = &mut details.draft;
    draft.ssh_enabled = true;
    draft.ssh_host = property(handler, &["host"]).into();
    draft.ssh_port = port(
        handler
            .get("properties")
            .and_then(|properties| properties.get("port")),
    );
    let user = text(saved, "user");
    draft.ssh_user = if user.is_empty() {
        text(handler, "user")
    } else {
        user
    }
    .into();
    draft.ssh_authentication = match property(handler, &["authType"]) {
        "PUBLIC_KEY" => "public_key",
        "AGENT" => "agent",
        _ => "password",
    }
    .into();
    draft.ssh_identity_file = property(handler, &["keyPath"]).into();
    details.ssh_secret = text(saved, "password").into();
    let jumps = handler
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|properties| {
            properties
                .iter()
                .any(|(key, value)| key.starts_with("jumpServer") && value != &Value::Bool(false))
        });
    if jumps {
        details
            .notes
            .push("The SSH jump server is not imported. Add it on the SSH tab.".into());
    }
}
