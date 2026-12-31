use super::xml::{self, Element};
use super::{
    ImportApp, ImportLocations, ImportPlan, ImportedConnection, optional_contents, sources,
    unsupported,
};
use crate::connection_url::{
    ConnectionDetails, driver_for_scheme, parse_connection_url, set_tls, tls_mode,
};
use std::path::Path;

const LOCAL_FILE: &str = "dataSources.local.xml";
const TUNNEL_FILE: &str = "sshConfigs.xml";

struct Project<'a> {
    folder: &'a Path,
    local: Element,
    tunnels: Vec<Element>,
}

pub(super) fn read(
    text: &str,
    file: &Path,
    locations: &ImportLocations,
) -> Result<ImportPlan, String> {
    let root = xml::parse(&without_markers(text))?;
    let mut plan = ImportPlan::new(ImportApp::DataGrip);
    let project = Project {
        folder: project_folder(file),
        local: beside(file, LOCAL_FILE, &mut plan.notes),
        tunnels: std::iter::once(file.with_file_name(TUNNEL_FILE))
            .chain(
                locations
                    .jetbrains()
                    .into_iter()
                    .map(|ide| ide.join("options").join(TUNNEL_FILE)),
            )
            .map(|path| beside(&path, TUNNEL_FILE, &mut plan.notes))
            .collect(),
    };
    let mut found = Vec::new();
    root.descendants("data-source", &mut found);
    for source in found {
        plan.add(
            source.attribute("name").to_owned(),
            read_source(source, &project),
        );
    }
    Ok(plan)
}

fn without_markers(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn project_folder(file: &Path) -> &Path {
    let folder = file.parent().unwrap_or(file);
    if folder.file_name().is_some_and(|name| name == ".idea") {
        folder.parent().unwrap_or(folder)
    } else {
        folder
    }
}

fn beside(file: &Path, name: &str, notes: &mut Vec<String>) -> Element {
    let read = optional_contents(&file.with_file_name(name)).and_then(|bytes| {
        let Some(bytes) = bytes else {
            return Ok(Element::default());
        };
        xml::parse(std::str::from_utf8(&bytes).map_err(|_| format!("{name} is not text."))?)
    });
    read.unwrap_or_else(|error| {
        notes.push(format!("ChoscorDB did not read {name}. {error}"));
        Element::default()
    })
}

fn read_source(source: &Element, project: &Project<'_>) -> Result<ImportedConnection, String> {
    let mut found = Vec::new();
    project.local.descendants("data-source", &mut found);
    let id = source.attribute("uuid");
    let local = found
        .into_iter()
        .find(|local| !id.is_empty() && local.attribute("uuid") == id);
    let url = source.child_text("jdbc-url");
    let driver = source.child_text("driver-ref");
    if url.is_empty() {
        return Err("The data source has no URL.".into());
    }
    if url_driver(url).is_none() {
        return Err(unsupported(driver));
    }
    let mut details = parse_connection_url(url)?;
    details.draft.name.clear();
    details.draft.path = expanded(&details.draft.path, project.folder);
    details.draft.read_only = [
        source.attribute("read-only"),
        source.child_text("read-only"),
    ]
    .iter()
    .any(|value| value.eq_ignore_ascii_case("true"));
    for settings in [Some(source), local].into_iter().flatten() {
        let user = settings.child_text("user-name");
        if !user.is_empty() {
            details.draft.user = user.into();
        }
        read_certificates(&mut details, settings, project.folder);
        read_tunnel(&mut details, settings, project);
    }
    Ok(ImportedConnection {
        details,
        folder: folder(source),
        ..Default::default()
    })
}

fn url_driver(url: &str) -> Option<&'static str> {
    let url = url.strip_prefix("jdbc:").unwrap_or(url);
    let url = url.strip_prefix("jtds:").unwrap_or(url);
    let scheme = url.split(':').next().unwrap_or_default();
    driver_for_scheme(scheme.strip_suffix("+srv").unwrap_or(scheme))
}

fn folder(source: &Element) -> String {
    [
        source.attribute("group-name"),
        source.attribute("group"),
        source.child_text("group-name"),
        source.child_text("group"),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or_default()
    .replace('/', " / ")
}

fn expanded(path: &str, project: &Path) -> String {
    let home = sources::home().unwrap_or_default();
    path.replace("$PROJECT_DIR$", &project.to_string_lossy())
        .replace("$USER_HOME$", &home.to_string_lossy())
}

fn enabled<'a>(settings: &'a Element, name: &str) -> Option<&'a Element> {
    settings
        .child(name)
        .filter(|child| child.child_text("enabled") == "true")
}

fn read_certificates(details: &mut ConnectionDetails, settings: &Element, project: &Path) {
    let Some(tls) = enabled(settings, "ssl-config") else {
        return;
    };
    let draft = &mut details.draft;
    set_tls(draft, tls_mode(tls.child_text("mode")).unwrap_or("require"));
    draft.root_certificate = expanded(tls.child_text("ca-cert"), project);
    draft.tls_client_identity = expanded(tls.child_text("client-cert"), project);
    draft.tls_client_key = expanded(tls.child_text("client-key"), project);
}

fn read_tunnel(details: &mut ConnectionDetails, settings: &Element, project: &Project<'_>) {
    let Some(ssh) = enabled(settings, "ssh-properties") else {
        return;
    };
    let id = ssh.child_text("ssh-config-id");
    let mut tunnels = Vec::new();
    for file in &project.tunnels {
        file.descendants("sshConfig", &mut tunnels);
    }
    let Some(tunnel) = tunnels
        .into_iter()
        .find(|tunnel| tunnel.attribute("id") == id)
    else {
        details.notes.push(
            "ChoscorDB did not find the SSH tunnel of DataGrip. Enter it on the SSH tab.".into(),
        );
        return;
    };
    let draft = &mut details.draft;
    draft.ssh_enabled = true;
    draft.ssh_host = tunnel.attribute("host").into();
    draft.ssh_port = tunnel.attribute("port").parse().unwrap_or_default();
    draft.ssh_user = tunnel.attribute("username").into();
    draft.ssh_identity_file = expanded(tunnel.attribute("keyPath"), project.folder);
    draft.ssh_authentication = match tunnel.attribute("authType") {
        "KEY_PAIR" => "public_key",
        "OPEN_SSH" => "agent",
        _ => "password",
    }
    .into();
}
