use crate::{BridgeEngine, ffi, profile_draft, submit};
use choscordb_core::connection_import::{
    self, ImportLocations, ImportPlan, ImportedConnection, SkippedConnection,
};
use choscordb_core::profile_draft::driver_form;
use choscordb_core::{ConnectionProfile, ImportedIds, ProfileImport, result_export_dialects};
use choscordb_driver_api::Secret;
use std::path::Path;

struct Entry {
    profile: ConnectionProfile,
    folder: String,
    password: String,
    ssh_secret: String,
}

#[derive(Default)]
pub struct OpenedConnectionImport {
    entries: Vec<Entry>,
    shown: ffi::ConnectionImportDto,
}

impl OpenedConnectionImport {
    pub(crate) fn failed(error: String) -> Self {
        Self {
            entries: Vec::new(),
            shown: ffi::ConnectionImportDto {
                error,
                ..Default::default()
            },
        }
    }
}

pub fn connection_import_sources() -> Vec<ffi::ConnectionImportSourceDto> {
    ImportLocations::for_user().map_or_else(Vec::new, |locations| {
        connection_import::import_sources(&locations)
            .into_iter()
            .map(|source| ffi::ConnectionImportSourceDto {
                title: source.title,
                path: source.path.to_string_lossy().into_owned(),
            })
            .collect()
    })
}

pub fn connection_import_read(
    path: &str,
    saved: Vec<ffi::ProfileDto>,
) -> Box<OpenedConnectionImport> {
    Box::new(match connection_import::read_import(Path::new(path)) {
        Ok(plan) => prepared(plan, &saved),
        Err(error) => OpenedConnectionImport::failed(error),
    })
}

pub fn connection_import_shown(import: &OpenedConnectionImport) -> ffi::ConnectionImportDto {
    import.shown.clone()
}

fn prepared(plan: ImportPlan, saved: &[ffi::ProfileDto]) -> OpenedConnectionImport {
    let saved: Vec<_> = saved.iter().map(profile_draft::draft).collect();
    let mut import = OpenedConnectionImport::default();
    import.shown.has_passwords = plan.has_passwords();
    import.shown.notes = plan.notes.join(" ");
    let mut skipped = plan.skipped;
    for connection in plan.connections {
        let known = saved
            .iter()
            .any(|draft| connection_import::same_target(draft, &connection.details.draft));
        let name = connection.details.draft.name.clone();
        match entry(connection, known) {
            Ok((entry, row)) => {
                import.entries.push(entry);
                import.shown.rows.push(row);
            }
            Err(reason) => skipped.push(SkippedConnection { name, reason }),
        }
    }
    for connection in skipped {
        import.shown.rows.push(ffi::ConnectionImportRowDto {
            name: connection.name,
            status: format!("Skipped. {}", connection.reason),
            ..Default::default()
        });
    }
    import
}

fn entry(
    connection: ImportedConnection,
    known: bool,
) -> Result<(Entry, ffi::ConnectionImportRowDto), String> {
    let details = connection.details;
    let draft = &details.draft;
    let row = ffi::ConnectionImportRowDto {
        name: draft.name.clone(),
        driver: driver_title(&draft.driver).into(),
        address: address(draft),
        folder: connection.folder.clone(),
        status: [if known { "Already saved." } else { "Ready." }]
            .into_iter()
            .chain(details.notes.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        available: true,
        selected: !known,
    };
    let dto = ffi::ProfileDto {
        environment: connection.environment.code().into(),
        ..Default::default()
    };
    let profile = crate::profile_for_save(profile_draft::apply(dto, details.draft))?;
    let entry = Entry {
        profile,
        folder: connection.folder,
        password: details.password,
        ssh_secret: details.ssh_secret,
    };
    Ok((entry, row))
}

fn driver_title(driver: &str) -> &str {
    if driver == "mariadb" {
        return "MariaDB";
    }
    result_export_dialects()
        .iter()
        .find(|(id, _)| *id == driver)
        .map_or(driver, |(_, title)| title)
}

fn address(draft: &choscordb_core::profile_draft::ProfileDraft) -> String {
    if !driver_form(&draft.driver).server {
        return draft.path.clone();
    }
    let server = if draft.host.starts_with('/') {
        draft.host.clone()
    } else {
        format!("{}:{}", draft.host, draft.port)
    };
    if draft.database.is_empty() {
        server
    } else {
        format!("{server}/{}", draft.database)
    }
}

fn secret(text: &str, kept: bool) -> Option<Secret> {
    (kept && !text.is_empty()).then(|| Secret::new(text))
}

pub fn profile_import(
    engine: &mut BridgeEngine,
    import: &OpenedConnectionImport,
    rows: Vec<u32>,
    passwords: bool,
    token: u64,
) -> ffi::Submit {
    submit(engine, |engine| {
        let imports: Vec<_> = rows
            .into_iter()
            .filter_map(|row| import.entries.get(usize::try_from(row).ok()?))
            .map(|entry| ProfileImport {
                profile: entry.profile.clone(),
                folder: entry.folder.clone(),
                password: secret(&entry.password, passwords),
                ssh_secret: secret(&entry.ssh_secret, passwords),
            })
            .collect();
        if imports.is_empty() {
            return Err("Choose at least one connection.".into());
        }
        engine
            .profile_import(imports, token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}

pub fn profile_import_undo(
    engine: &mut BridgeEngine,
    profiles: Vec<String>,
    folders: Vec<String>,
    token: u64,
) -> ffi::Submit {
    submit(engine, |engine| {
        engine
            .profile_import_undo(ImportedIds { profiles, folders }, token)
            .map(|()| token)
            .map_err(|error| error.to_string())
    })
}
