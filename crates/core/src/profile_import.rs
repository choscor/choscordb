use crate::profiles::{Command, CredentialUpdate, CredentialUpdates, execute, storage_error};
use crate::{ConnectionProfile, Engine, Event, SubmitError};
use choscordb_credentials::CredentialStore;
use choscordb_driver_api::{DriverError, Secret};
use choscordb_storage::{Storage, StorageError};
use std::collections::HashMap;

pub struct ProfileImport {
    pub profile: ConnectionProfile,
    pub folder: String,
    pub password: Option<Secret>,
    pub ssh_secret: Option<Secret>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedIds {
    pub profiles: Vec<String>,
    pub folders: Vec<String>,
}

pub(crate) enum ImportCommand {
    Import(Vec<ProfileImport>),
    Undo(ImportedIds),
}

pub(crate) fn run(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    command: ImportCommand,
    request_token: u64,
) -> Result<Event, DriverError> {
    match command {
        ImportCommand::Import(imports) => {
            let mut imported = ImportedIds::default();
            match import_all(storage, credentials, imports, &mut imported) {
                Ok(()) => Ok(Event::ProfilesImported {
                    request_token,
                    imported,
                }),
                Err(mut error) => {
                    if let Err(left) = undo(storage, credentials, &imported) {
                        error.message = format!(
                            "{} Some imported connections stay in the list: {}",
                            error.message, left.message
                        );
                    }
                    Err(error)
                }
            }
        }
        ImportCommand::Undo(imported) => {
            undo(storage, credentials, &imported)?;
            Ok(Event::ProfileFoldersChanged { request_token })
        }
    }
}

fn import_all(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    imports: Vec<ProfileImport>,
    imported: &mut ImportedIds,
) -> Result<(), DriverError> {
    let mut folders: HashMap<String, String> = storage
        .profile_folders()
        .map_err(storage_error)?
        .into_iter()
        .map(|folder| (folder.name.to_lowercase(), folder.id))
        .collect();
    for import in imports {
        let mut profile = import.profile;
        profile.group_id = folder(storage, &import.folder, &mut folders, imported)?;
        let (id, name) = (profile.id.clone(), profile.name.clone());
        let updates = CredentialUpdates {
            ssh: replaced(import.ssh_secret),
            ..CredentialUpdates::database(replaced(import.password))
        };
        execute(
            storage,
            credentials,
            &mut None,
            Command::Save(Box::new(profile), updates, 0),
        )
        .map_err(|mut error| {
            error.message = format!("Could not import {name}. {}", error.message);
            error
        })?;
        imported.profiles.push(id);
    }
    Ok(())
}

fn replaced(secret: Option<Secret>) -> CredentialUpdate {
    secret.map_or(CredentialUpdate::Keep, CredentialUpdate::Replace)
}

fn folder(
    storage: &mut Storage,
    name: &str,
    folders: &mut HashMap<String, String>,
    imported: &mut ImportedIds,
) -> Result<Option<String>, DriverError> {
    if name.is_empty() {
        return Ok(None);
    }
    if let Some(id) = folders.get(&name.to_lowercase()) {
        return Ok(Some(id.clone()));
    }
    let id = uuid::Uuid::new_v4().to_string();
    storage
        .save_profile_folder(&id, name)
        .map_err(storage_error)?;
    folders.insert(name.to_lowercase(), id.clone());
    imported.folders.push(id.clone());
    Ok(Some(id))
}

fn undo(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    imported: &ImportedIds,
) -> Result<(), DriverError> {
    for id in &imported.profiles {
        execute(
            storage,
            credentials,
            &mut None,
            Command::Delete(id.clone(), 0),
        )?;
    }
    let used: Vec<_> = storage
        .profiles()
        .map_err(storage_error)?
        .into_iter()
        .filter_map(|profile| profile.group_id)
        .collect();
    for id in imported.folders.iter().filter(|id| !used.contains(id)) {
        match storage.delete_profile_folder(id) {
            Ok(()) | Err(StorageError::FolderMissing) => {}
            Err(error) => return Err(storage_error(error)),
        }
    }
    Ok(())
}

impl Engine {
    pub fn profile_import(
        &self,
        imports: Vec<ProfileImport>,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_profile(Command::Import(ImportCommand::Import(imports), token))
    }

    pub fn profile_import_undo(
        &self,
        imported: ImportedIds,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_profile(Command::Import(ImportCommand::Undo(imported), token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_and_its_undo_refresh_the_assistant_policy() {
        for command in [
            ImportCommand::Import(Vec::new()),
            ImportCommand::Undo(ImportedIds::default()),
        ] {
            assert!(Command::Import(command, 1).changes_assistant_policy());
        }
    }
}
