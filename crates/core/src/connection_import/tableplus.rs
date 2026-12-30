use super::{
    ImportApp, ImportPlan, ImportedConnection, driver_named, environment_named, optional_contents,
    unsupported,
};
use crate::connection_url::ConnectionDetails;
use crate::profile_draft::driver_form;
use plist::{Dictionary, Value};
use std::collections::HashMap;
use std::path::Path;

const MAX_GROUP_DEPTH: usize = 8;

pub(super) fn read(bytes: &[u8], file: &Path) -> Result<ImportPlan, String> {
    let connections = entries(bytes).ok_or("This file has no TablePlus connections.")?;
    let mut plan = ImportPlan::new(ImportApp::TablePlus);
    plan.notes.push(
        "TablePlus keeps passwords in the system keychain. Enter them after the import.".into(),
    );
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
    let groups: HashMap<String, (String, String)> = groups
        .iter()
        .map(|group| {
            (
                text(group, "ID"),
                (text(group, "Name"), text(group, "GroupID")),
            )
        })
        .collect();
    for connection in &connections {
        plan.add(
            text(connection, "ConnectionName"),
            read_connection(connection, &groups),
        );
    }
    Ok(plan)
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

fn enabled(entry: &Dictionary, key: &str) -> bool {
    match entry.get(key) {
        Some(Value::Boolean(value)) => *value,
        Some(Value::Integer(number)) => number.as_signed() == Some(1),
        _ => false,
    }
}

fn folder(id: &str, groups: &HashMap<String, (String, String)>) -> String {
    let mut names = Vec::new();
    let mut next = id;
    while let Some((name, parent)) = groups.get(next) {
        names.push(name.as_str());
        if names.len() == MAX_GROUP_DEPTH {
            break;
        }
        next = parent;
    }
    names.reverse();
    names.join(" / ")
}

fn read_connection(
    entry: &Dictionary,
    groups: &HashMap<String, (String, String)>,
) -> Result<ImportedConnection, String> {
    let name = text(entry, "Driver");
    let driver = driver_named(&name).ok_or_else(|| unsupported(&name))?;
    let mut details = ConnectionDetails::default();
    let draft = &mut details.draft;
    draft.driver = driver.into();
    if driver_form(driver).server {
        draft.host = if enabled(entry, "isUseSocket") {
            text(entry, "DatabaseSocket")
        } else {
            text(entry, "DatabaseHost")
        };
        draft.port = text(entry, "DatabasePort").parse().unwrap_or_default();
        draft.user = text(entry, "DatabaseUser");
        draft.database = text(entry, "DatabaseName");
    } else {
        draft.path = text(entry, "DatabasePath");
    }
    if enabled(entry, "isOverSSH") {
        read_tunnel(&mut details, entry);
    }
    if !matches!(text(entry, "tLSMode").as_str(), "" | "0") {
        details
            .notes
            .push("TablePlus uses its own SSL mode here. Check the SSL tab.".into());
    }
    Ok(ImportedConnection {
        details,
        folder: folder(&text(entry, "GroupID"), groups),
        environment: environment_named(&text(entry, "Enviroment")),
    })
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
        draft.ssh_identity_file = text(entry, "ServerPrivateKeyName");
        if !Path::new(&draft.ssh_identity_file).is_absolute() {
            details
                .notes
                .push("Choose the SSH key file on the SSH tab.".into());
        }
    }
}
