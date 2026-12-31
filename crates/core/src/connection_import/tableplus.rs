use super::{
    ImportApp, ImportFailure, ImportPlan, ImportedConnection, driver_named, environment_named,
    optional_contents, sources, unsupported,
};
use crate::connection_url::{ConnectionDetails, set_tls};
use crate::profile_draft::driver_form;
use plist::{Dictionary, Value};
use std::collections::HashMap;
use std::path::Path;

const MAX_GROUP_DEPTH: usize = 8;
const NO_CONNECTIONS: &str = "This file has no TablePlus connections.";

pub(super) fn read(bytes: &[u8], file: &Path) -> Result<ImportPlan, String> {
    let connections = entries(bytes).ok_or(NO_CONNECTIONS)?;
    let mut plan = ImportPlan::new(ImportApp::TablePlus);
    let groups = match optional_contents(&file.with_file_name("ConnectionGroups.plist")) {
        Ok(None) => Vec::new(),
        Ok(Some(bytes)) => entries(&bytes).unwrap_or_else(|| {
            plan.notes
                .push("ChoscorDB did not read the TablePlus groups.".into());
            Vec::new()
        }),
        Err(error) => {
            plan.notes.push(error);
            Vec::new()
        }
    };
    add_connections(&mut plan, &connections, &groups);
    Ok(plan)
}

pub(super) fn read_export(bytes: &[u8]) -> Result<ImportPlan, ImportFailure> {
    let entries = entries(bytes)
        .or_else(|| exported(bytes))
        .ok_or(NO_CONNECTIONS)?;
    let (groups, connections): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| text(entry, "Driver").is_empty() && !text(entry, "Name").is_empty());
    let mut plan = ImportPlan::new(ImportApp::TablePlus);
    add_connections(&mut plan, &connections, &groups);
    Ok(plan)
}

fn exported(bytes: &[u8]) -> Option<Vec<Dictionary>> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    let list = text.strip_prefix('[')?.trim_start();
    let list = list.strip_prefix(',').unwrap_or(list);
    serde_json::from_str(&format!("[{list}")).ok()
}

#[derive(Default)]
struct Groups {
    named: HashMap<String, (String, String)>,
    of_connection: HashMap<String, String>,
}

impl Groups {
    fn of(entries: &[Dictionary]) -> Self {
        let mut groups = Self::default();
        for entry in entries {
            let id = text(entry, "ID");
            for member in entry
                .get("Connections")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_string)
            {
                groups.of_connection.insert(member.to_owned(), id.clone());
            }
            let named = (text(entry, "Name"), text(entry, "GroupID"));
            groups.named.insert(id, named);
        }
        groups
    }

    fn folder(&self, entry: &Dictionary) -> String {
        let mut next = text(entry, "GroupID");
        if !self.named.contains_key(&next)
            && let Some(id) = self.of_connection.get(&text(entry, "ID"))
        {
            next.clone_from(id);
        }
        let mut names = Vec::new();
        while let Some((name, parent)) = self.named.get(&next) {
            names.push(name.as_str());
            if names.len() == MAX_GROUP_DEPTH {
                break;
            }
            next.clone_from(parent);
        }
        names.reverse();
        names.join(" / ")
    }
}

fn add_connections(plan: &mut ImportPlan, connections: &[Dictionary], groups: &[Dictionary]) {
    let groups = Groups::of(groups);
    for connection in connections {
        plan.add(
            text(connection, "ConnectionName"),
            read_connection(connection, &groups),
        );
    }
}

fn entries(bytes: &[u8]) -> Option<Vec<Dictionary>> {
    let root = Value::from_reader(std::io::Cursor::new(bytes)).ok()?;
    root.into_array()?
        .into_iter()
        .map(Value::into_dictionary)
        .collect()
}

fn text(entry: &Dictionary, key: &str) -> String {
    match entry.get(key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Integer(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn secret(entry: &Dictionary, key: &str) -> String {
    entry
        .get(key)
        .and_then(Value::as_string)
        .unwrap_or_default()
        .to_owned()
}

fn enabled(entry: &Dictionary, key: &str) -> bool {
    match entry.get(key) {
        Some(Value::Boolean(value)) => *value,
        Some(Value::Integer(number)) => number.as_signed() == Some(1),
        _ => false,
    }
}

fn read_connection(entry: &Dictionary, groups: &Groups) -> Result<ImportedConnection, String> {
    let name = text(entry, "Driver");
    let driver = driver_named(&name).ok_or_else(|| unsupported(&name))?;
    if driver == "redis" && !matches!(text(entry, "DriverVersion").as_str(), "" | "0") {
        return Err("ChoscorDB cannot open Redis Sentinel connections.".into());
    }
    let mut details = ConnectionDetails {
        password: secret(entry, "DatabasePassword"),
        ssh_secret: secret(entry, "ServerPassword"),
        ..Default::default()
    };
    let draft = &mut details.draft;
    draft.driver = driver.into();
    if driver_form(driver).server {
        draft.host = if enabled(entry, "isUseSocket") || enabled(entry, "UseSock") {
            text(entry, "DatabaseSocket")
        } else {
            text(entry, "DatabaseHost")
        };
        draft.port = text(entry, "DatabasePort").parse().unwrap_or_default();
        draft.user = text(entry, "DatabaseUser");
        draft.database = text(entry, "DatabaseName");
    } else {
        draft.path = ["DatabasePath", "DatabaseHost"]
            .iter()
            .map(|key| text(entry, key))
            .find(|path| !path.is_empty())
            .unwrap_or_default();
    }
    if enabled(entry, "isOverSSH") {
        read_tunnel(&mut details, entry);
    }
    read_encryption(&mut details, entry);
    if !matches!(text(entry, "SafeModeLevel").as_str(), "" | "0") {
        details
            .notes
            .push("The safe mode of TablePlus is not imported. Set the safety level.".into());
    }
    let folder = groups.folder(entry);
    if folder.is_empty() && !matches!(text(entry, "GroupID").as_str(), "" | "0") {
        details
            .notes
            .push("The name of its TablePlus group is not in this file.".into());
    }
    Ok(ImportedConnection {
        details,
        folder,
        environment: environment_named(&text(entry, "Enviroment")),
    })
}

fn encryption(driver: &str, code: &str) -> Option<(&'static str, bool)> {
    Some(match (driver, code) {
        ("postgres" | "mysql", "1") => ("disable", true),
        ("postgres" | "mysql", "2") | ("mariadb", "1") => ("require", true),
        ("postgres", "3") => ("prefer", true),
        ("postgres", "4") => ("verify_ca", true),
        ("postgres" | "mysql", "5") | ("mariadb", "2") => ("verify_full", true),
        ("mysql", "3") => ("verify_ca", false),
        ("mysql", "4") => ("verify_full", false),
        ("redis", "1") => ("require", true),
        _ => return None,
    })
}

fn read_encryption(details: &mut ConnectionDetails, entry: &Dictionary) {
    let code = text(entry, "tLSMode");
    let known = encryption(&details.draft.driver, &code);
    if let Some((mode, _)) = known {
        set_tls(&mut details.draft, mode);
    }
    let certain = known.is_some_and(|(_, certain)| certain);
    if !certain && !matches!(code.as_str(), "" | "0") {
        details
            .notes
            .push("ChoscorDB is not sure of the SSL mode in TablePlus. Check the SSL tab.".into());
    }
    let has_files = match entry.get("TlsKeyPaths") {
        Some(Value::Array(files)) => files
            .iter()
            .filter_map(Value::as_string)
            .any(|file| !file.is_empty()),
        _ => false,
    };
    if has_files {
        details
            .notes
            .push("Choose the SSL certificate files on the SSL tab.".into());
    }
}

fn read_tunnel(details: &mut ConnectionDetails, entry: &Dictionary) {
    let draft = &mut details.draft;
    draft.ssh_enabled = true;
    draft.ssh_host = text(entry, "ServerAddress");
    draft.ssh_port = text(entry, "ServerPort").parse().unwrap_or_default();
    draft.ssh_user = text(entry, "ServerUser");
    draft.ssh_authentication = "password".into();
    if enabled(entry, "isUsePrivateKey") {
        draft.ssh_authentication = "public_key".into();
        draft.ssh_identity_file = key_file(&text(entry, "ServerPrivateKeyName"));
        if !Path::new(&draft.ssh_identity_file).is_absolute() {
            details
                .notes
                .push("Choose the SSH key file on the SSH tab.".into());
        }
    }
}

fn key_file(name: &str) -> String {
    sources::home()
        .map(|home| home.join(".ssh").join(name))
        .filter(|file| !name.is_empty() && file.is_file())
        .map_or_else(
            || name.to_owned(),
            |file| file.to_string_lossy().into_owned(),
        )
}
