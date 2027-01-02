use crate::assistant::{Opened, Policy};
use crate::deleted_profile::DeletedProfile;
use crate::profile_import::ImportCommand;
use crate::{ConnectionProfile, Engine, Event, SubmitError};
use choscordb_credentials::{CredentialStore, MAX_SECRET_BYTES};
use choscordb_driver_api::{
    Connection, ConnectionId, ConnectionOptions, DatabaseDriver, DriverCapabilities,
    MeasuredPlanFormat, ServerSettings,
};
use choscordb_driver_api::{DriverError, ErrorKind, Secret, send_reply};
use choscordb_storage::{Storage, StorageError};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::oneshot;
pub enum CredentialUpdate {
    Keep,
    Replace(Secret),
    Clear,
}
pub struct CredentialUpdates {
    pub database: CredentialUpdate,
    pub ssh: CredentialUpdate,
    pub ssh_private_key: CredentialUpdate,
    pub tls: CredentialUpdate,
    pub proxy: CredentialUpdate,
    pub ssh_jumps: std::collections::BTreeMap<String, CredentialUpdate>,
    pub ssh_jump_private_keys: std::collections::BTreeMap<String, CredentialUpdate>,
}
impl CredentialUpdates {
    pub(crate) fn database(update: CredentialUpdate) -> Self {
        Self {
            database: update,
            ssh: CredentialUpdate::Keep,
            ssh_private_key: CredentialUpdate::Keep,
            tls: CredentialUpdate::Keep,
            proxy: CredentialUpdate::Keep,
            ssh_jumps: Default::default(),
            ssh_jump_private_keys: Default::default(),
        }
    }
}
#[derive(Default)]
pub struct ProfileSecrets {
    pub database: Option<Secret>,
    pub ssh: Option<Secret>,
    pub ssh_private_key: Option<Secret>,
    pub tls: Option<Secret>,
    pub proxy: Option<Secret>,
    pub ssh_jumps: std::collections::BTreeMap<String, Secret>,
    pub ssh_jump_private_keys: std::collections::BTreeMap<String, Secret>,
}
impl ProfileSecrets {
    fn copied(&self) -> Self {
        let one = |secret: &Option<Secret>| secret.as_ref().map(copy_secret);
        let each = |secrets: &std::collections::BTreeMap<String, Secret>| {
            secrets
                .iter()
                .map(|(hop, secret)| (hop.clone(), copy_secret(secret)))
                .collect()
        };
        Self {
            database: one(&self.database),
            ssh: one(&self.ssh),
            ssh_private_key: one(&self.ssh_private_key),
            tls: one(&self.tls),
            proxy: one(&self.proxy),
            ssh_jumps: each(&self.ssh_jumps),
            ssh_jump_private_keys: each(&self.ssh_jump_private_keys),
        }
    }
    fn or_entered(self, entered: &Self) -> Self {
        let Self {
            database,
            ssh,
            ssh_private_key,
            tls,
            proxy,
            ssh_jumps,
            ssh_jump_private_keys,
        } = entered.copied();
        let mut merged = self;
        merged.database = merged.database.or(database);
        merged.ssh = merged.ssh.or(ssh);
        merged.ssh_private_key = merged.ssh_private_key.or(ssh_private_key);
        merged.tls = merged.tls.or(tls);
        merged.proxy = merged.proxy.or(proxy);
        for (hop, secret) in ssh_jumps {
            merged.ssh_jumps.entry(hop).or_insert(secret);
        }
        for (hop, secret) in ssh_jump_private_keys {
            merged.ssh_jump_private_keys.entry(hop).or_insert(secret);
        }
        merged
    }
}
fn copy_secret(secret: &Secret) -> Secret {
    Secret::new(secret.expose())
}
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
pub(crate) enum Command {
    HistoryWrite(crate::query_history::Write),
    MetadataCache(crate::metadata_cache::Command),
    Recovery(crate::recovery::Command),
    List(u64),
    Save(Box<ConnectionProfile>, CredentialUpdates, u64),
    Resolve(String, oneshot::Sender<Result<Secret, DriverError>>),
    Duplicate(String, String, String, u64),
    Delete(String, u64),
    UndoDelete(String, u64),
    SetRowLimit(String, u32, u64),
    SavePassword(Box<crate::password_save::PasswordSave>),
    AssistantPolicy(oneshot::Sender<Result<(), DriverError>>),
    Folder(FolderChange, u64),
    Import(ImportCommand, u64),
}
pub enum FolderChange {
    Save {
        id: Option<String>,
        name: String,
        profile: Option<String>,
    },
    Delete(String),
    Collapse {
        id: String,
        collapsed: bool,
    },
    Move {
        profile: String,
        folder: Option<String>,
    },
}
impl Command {
    fn token(&self) -> u64 {
        match self {
            Self::List(t)
            | Self::Save(_, _, t)
            | Self::Duplicate(_, _, _, t)
            | Self::Delete(_, t)
            | Self::UndoDelete(_, t)
            | Self::SetRowLimit(_, _, t)
            | Self::Folder(_, t)
            | Self::Import(_, t) => *t,
            Self::SavePassword(save) => save.token(),
            Self::Resolve(..)
            | Self::HistoryWrite(_)
            | Self::MetadataCache(_)
            | Self::AssistantPolicy(_) => 0,
            Self::Recovery(command) => command.token(),
        }
    }
    pub(crate) fn changes_assistant_policy(&self) -> bool {
        match self {
            Self::Import(..)
            | Self::Save(..)
            | Self::Duplicate(..)
            | Self::Delete(..)
            | Self::UndoDelete(..)
            | Self::SavePassword(_)
            | Self::SetRowLimit(..) => true,
            Self::Recovery(command) => command.changes_assistant_policy(),
            _ => false,
        }
    }
}
type Opening = Result<(Storage, Option<std::fs::File>), StorageError>;
fn publish_policy(opening: &Opening, policy: &watch::Sender<Arc<Policy>>) {
    let read = match opening {
        Ok((storage, _)) => Policy::read(storage).map_err(storage_error),
        Err(error) => Err(DriverError::new(
            ErrorKind::Io,
            error.describe("Could not open the saved connections."),
        )),
    };
    policy.send_replace(Arc::new(read.unwrap_or_else(Policy::unreadable)));
}
fn finish_cleanup(
    opening: &mut Opening,
    credentials: &dyn CredentialStore,
    shutdown: &watch::Receiver<bool>,
) {
    if let Ok((storage, lock)) = opening
        && let Ok(_guard) = acquire_lock(lock.as_ref(), shutdown)
    {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the cleanup queue persists; the next profile save reports a cleanup failure as a warning"
        )]
        let _ = cleanup(storage, credentials);
    }
}
fn write_history(
    opening: &mut Opening,
    job: crate::query_history::Write,
) -> Result<(), DriverError> {
    match opening {
        Ok((storage, _)) => job.persist(storage),
        Err(error) => Err(DriverError::new(
            ErrorKind::Io,
            error.describe("Could not open the query history."),
        )),
    }
}
pub(crate) fn start(
    path: Option<PathBuf>,
    capacity: usize,
    events: crate::event_channel::EventSender,
    mut shutdown: watch::Receiver<bool>,
    runtime: Handle,
    credentials: Arc<dyn CredentialStore>,
    policy: watch::Sender<Arc<Policy>>,
) -> std::io::Result<mpsc::Sender<Command>> {
    let (sender, mut commands) = mpsc::channel::<Command>(capacity);
    std::thread::Builder::new()
        .name("choscordb-profiles".into())
        .spawn(move || {
            let mut storage = open_storage(path.clone());
            finish_cleanup(&mut storage, credentials.as_ref(), &shutdown);
            publish_policy(&storage, &policy);
            let mut deleted = None;
            loop {
                let command = runtime.block_on(async {
                    tokio::select! { biased;
                        _ = shutdown.wait_for(|s| *s) => None,
                        command = commands.recv() => command,
                    }
                });
                let Some(command) = command else { break };
                if storage.is_err() {
                    storage = open_storage(path.clone());
                    finish_cleanup(&mut storage, credentials.as_ref(), &shutdown);
                }
                if let Command::HistoryWrite(job) = command {
                    let query = job.query;
                    if let Err(error) = write_history(&mut storage, job) {
                        runtime.block_on(async {
                            tokio::select! {
                                _ = shutdown.wait_for(|s| *s) => {},
                                _ = events.send(Event::HistoryWriteFailed { query, error }) => {},
                            }
                        });
                    }
                    continue;
                }
                if let Command::MetadataCache(job) = command {
                    job.execute(storage.as_mut().ok().map(|(storage, _)| storage));
                    continue;
                }
                if let Command::AssistantPolicy(reply) = command {
                    publish_policy(&storage, &policy);
                    send_reply(reply, policy.borrow().readable());
                    continue;
                }
                let request_token = command.token();
                let changes_policy = command.changes_assistant_policy();
                let recovery = matches!(&command, Command::Recovery(_));
                let event = match storage.as_mut() {
                    Ok((storage, _)) if recovery => {
                        let Command::Recovery(command) = command else {
                            unreachable!()
                        };
                        crate::recovery::execute(storage, command)
                    }
                    Ok((storage, lock)) => {
                        let guard = acquire_lock(lock.as_ref(), &shutdown);
                        if let Command::Resolve(reference, reply) = command {
                            if !reply.is_closed() {
                                let result = guard.and_then(|_guard| {
                                    credentials.get(&reference).map_err(credential_error)
                                });
                                send_reply(reply, result);
                            }
                            continue;
                        }
                        guard.and_then(|_guard| {
                            execute(storage, credentials.as_ref(), &mut deleted, command)
                        })
                    }
                    Err(error) => {
                        let error = DriverError::new(
                            ErrorKind::Io,
                            error.describe(if recovery {
                                "Could not open the saved workspace."
                            } else {
                                "Could not open the saved connections."
                            }),
                        );
                        if let Command::Resolve(_, reply) = command {
                            send_reply(reply, Err(error));
                            continue;
                        }
                        Err(error)
                    }
                }
                .unwrap_or_else(|error| {
                    if recovery {
                        Event::RecoveryFailed {
                            request_token,
                            error,
                        }
                    } else {
                        Event::ProfileFailed {
                            request_token,
                            error,
                        }
                    }
                });
                if changes_policy {
                    publish_policy(&storage, &policy);
                }
                if !runtime.block_on(delivered(&mut shutdown, &events, event)) {
                    break;
                }
            }
        })?;
    Ok(sender)
}
async fn delivered(
    shutdown: &mut watch::Receiver<bool>,
    events: &crate::event_channel::EventSender,
    event: Event,
) -> bool {
    tokio::select! { biased;
        _ = shutdown.wait_for(|stop| *stop) => false,
        result = events.send(event) => result.is_ok(),
    }
}
pub(crate) fn credential_error(error: choscordb_credentials::CredentialError) -> DriverError {
    DriverError::new(ErrorKind::Io, error.to_string())
}
pub(crate) fn storage_error(error: StorageError) -> DriverError {
    let (kind, message) = match &error {
        StorageError::InvalidProfile => (ErrorKind::InvalidInput, "Connection fields are invalid"),
        StorageError::ResourceLimit => {
            (ErrorKind::ResourceLimit, "Connection storage limit reached")
        }
        StorageError::ProfileMissing => (ErrorKind::StaleHandle, "Connection no longer exists"),
        StorageError::FolderMissing => (ErrorKind::StaleHandle, "The folder no longer exists."),
        StorageError::InvalidFolder(message) => (ErrorKind::InvalidInput, message.as_str()),
        _ => {
            return DriverError::new(
                ErrorKind::Io,
                error.describe("Could not save or read the connections."),
            );
        }
    };
    DriverError::new(kind, message)
}
pub(crate) fn cleanup(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
) -> Result<(), DriverError> {
    let mut failed = false;
    let referenced: std::collections::HashSet<_> = storage
        .profiles()
        .map_err(storage_error)?
        .into_iter()
        .flat_map(|profile| profile.credential_references())
        .collect();
    for reference in storage
        .pending_credential_cleanup()
        .map_err(storage_error)?
    {
        if referenced.contains(&reference) {
            continue;
        }
        if credentials.delete(&reference).is_ok() {
            storage
                .acknowledge_credential_cleanup(&reference)
                .map_err(storage_error)?;
        } else {
            failed = true;
        }
    }
    if failed {
        Err(DriverError::new(
            ErrorKind::Io,
            "Saved connection changes, but credential cleanup is pending",
        ))
    } else {
        Ok(())
    }
}
fn list(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    request_token: u64,
) -> Result<Event, DriverError> {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the cleanup queue persists; the next profile save reports a cleanup failure as a warning"
    )]
    let _ = cleanup(storage, credentials);
    list_profiles(storage, request_token)
}
fn undo_delete(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    deleted: &mut Option<DeletedProfile>,
    id: &str,
    request_token: u64,
) -> Result<Event, DriverError> {
    let kept = deleted.take_if(|kept| kept.is(id)).ok_or_else(|| {
        DriverError::new(
            ErrorKind::InvalidInput,
            "The deleted connection is no longer kept. Create the connection again.",
        )
    })?;
    match kept.restore(storage, credentials) {
        Ok(profile) => Ok(Event::ProfileSaved {
            request_token,
            profile: Box::new(profile),
            warning: None,
        }),
        Err(error) => {
            *deleted = Some(kept);
            Err(error)
        }
    }
}
fn delete(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    deleted: &mut Option<DeletedProfile>,
    id: String,
    request_token: u64,
) -> Result<Event, DriverError> {
    let kept = DeletedProfile::read(storage, credentials, &id)?;
    storage.delete_profile(&id).map_err(storage_error)?;
    *deleted = kept;
    let warning = cleanup(storage, credentials)
        .err()
        .map(|_| "Credential cleanup will be retried".into());
    Ok(Event::ProfileDeleted {
        request_token,
        id,
        warning,
    })
}
pub(crate) fn execute(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    deleted: &mut Option<DeletedProfile>,
    command: Command,
) -> Result<Event, DriverError> {
    match command {
        Command::List(request_token) => list(storage, credentials, request_token),
        Command::Save(mut profile, mut updates, request_token) => {
            let previous = storage.profile(&profile.id).map_err(storage_error)?;
            let mut created = Vec::new();
            let database = prepare_credential_update(
                storage,
                credentials,
                previous.as_ref().and_then(|p| p.credential_ref.clone()),
                updates.database,
            );
            let (database, new_reference) = database?;
            created.extend(new_reference);
            let ssh = prepare_credential_update(
                storage,
                credentials,
                previous.as_ref().and_then(|p| p.ssh_credential_ref.clone()),
                updates.ssh,
            );
            let ssh = match ssh {
                Ok((reference, new_reference)) => {
                    created.extend(new_reference);
                    reference
                }
                Err(error) => {
                    discard_created_credentials(storage, credentials, &created);
                    return Err(error);
                }
            };
            let ssh_private_key = if inline_target(&profile) {
                match prepare_credential_update(
                    storage,
                    credentials,
                    previous
                        .as_ref()
                        .and_then(|p| p.ssh_private_key_ref.clone()),
                    updates.ssh_private_key,
                ) {
                    Ok((reference, new_reference)) => {
                        created.extend(new_reference);
                        reference
                    }
                    Err(error) => {
                        discard_created_credentials(storage, credentials, &created);
                        return Err(error);
                    }
                }
            } else {
                None
            };
            let tls = prepare_credential_update(
                storage,
                credentials,
                previous.as_ref().and_then(|p| p.tls_credential_ref.clone()),
                updates.tls,
            );
            let tls = match tls {
                Ok((reference, new_reference)) => {
                    created.extend(new_reference);
                    reference
                }
                Err(error) => {
                    discard_created_credentials(storage, credentials, &created);
                    return Err(error);
                }
            };
            let proxy = prepare_credential_update(
                storage,
                credentials,
                previous
                    .as_ref()
                    .and_then(|p| p.proxy_credential_ref.clone()),
                updates.proxy,
            );
            let proxy = match proxy {
                Ok((reference, new_reference)) => {
                    created.extend(new_reference);
                    reference
                }
                Err(error) => {
                    discard_created_credentials(storage, credentials, &created);
                    return Err(error);
                }
            };
            let mut hop_references = std::collections::BTreeMap::new();
            for id in credential_hop_ids(&profile) {
                let old = previous
                    .as_ref()
                    .and_then(|p| p.ssh_jump_credential_refs.get(id))
                    .cloned();
                let update = updates
                    .ssh_jumps
                    .remove(id)
                    .unwrap_or(CredentialUpdate::Keep);
                match prepare_credential_update(storage, credentials, old, update) {
                    Ok((reference, new_reference)) => {
                        created.extend(new_reference);
                        if let Some(reference) = reference {
                            hop_references.insert(id.to_owned(), reference);
                        }
                    }
                    Err(error) => {
                        discard_created_credentials(storage, credentials, &created);
                        return Err(error);
                    }
                }
            }
            profile.ssh_jump_credential_refs = hop_references;
            let mut key_references = std::collections::BTreeMap::new();
            for id in inline_hop_ids(&profile) {
                let old = previous
                    .as_ref()
                    .and_then(|p| p.ssh_jump_private_key_refs.get(id))
                    .cloned();
                let update = updates
                    .ssh_jump_private_keys
                    .remove(id)
                    .unwrap_or(CredentialUpdate::Keep);
                match prepare_credential_update(storage, credentials, old, update) {
                    Ok((reference, new_reference)) => {
                        created.extend(new_reference);
                        if let Some(reference) = reference {
                            key_references.insert(id.to_owned(), reference);
                        }
                    }
                    Err(error) => {
                        discard_created_credentials(storage, credentials, &created);
                        return Err(error);
                    }
                }
            }
            profile.ssh_jump_private_key_refs = key_references;
            profile.ssh_private_key_ref = ssh_private_key;
            profile.proxy_credential_ref = proxy;
            profile.credential_ref = database;
            profile.ssh_credential_ref = ssh;
            profile.tls_credential_ref = tls;
            if let Err(error) = storage.save_profile(&profile) {
                discard_created_credentials(storage, credentials, &created);
                return Err(storage_error(error));
            }
            acknowledge_created_credentials(storage, &created);
            let warning = cleanup(storage, credentials)
                .err()
                .map(|_| "Connection saved; credential cleanup will be retried".into());
            Ok(Event::ProfileSaved {
                request_token,
                profile,
                warning,
            })
        }
        Command::Duplicate(source, id, name, request_token) => Ok(Event::ProfileSaved {
            request_token,
            profile: Box::new(
                storage
                    .duplicate_profile(&source, &id, &name)
                    .map_err(storage_error)?,
            ),
            warning: None,
        }),
        Command::SetRowLimit(id, row_limit, request_token) => {
            if !choscordb_sql_language::ROW_LIMIT_CHOICES.contains(&row_limit) {
                return Err(DriverError::new(
                    ErrorKind::InvalidInput,
                    "The row limit is not one of the listed choices.",
                ));
            }
            let mut profile = storage
                .profile(&id)
                .map_err(storage_error)?
                .ok_or_else(|| {
                    DriverError::new(
                        ErrorKind::InvalidInput,
                        "The connection profile no longer exists.",
                    )
                })?;
            profile.row_limit = row_limit;
            storage.save_profile(&profile).map_err(storage_error)?;
            Ok(Event::ProfileSaved {
                request_token,
                profile: Box::new(profile),
                warning: None,
            })
        }
        Command::SavePassword(save) => save.store(storage, credentials),
        Command::UndoDelete(id, request_token) => {
            undo_delete(storage, credentials, deleted, &id, request_token)
        }
        Command::Delete(id, request_token) => {
            delete(storage, credentials, deleted, id, request_token)
        }
        Command::Folder(change, token) => change_folder(storage, change, token),
        Command::Import(command, token) => {
            crate::profile_import::run(storage, credentials, command, token)
        }
        Command::Resolve(..)
        | Command::Recovery(_)
        | Command::HistoryWrite(_)
        | Command::AssistantPolicy(_)
        | Command::MetadataCache(_) => unreachable!(),
    }
}

fn list_profiles(storage: &Storage, request_token: u64) -> Result<Event, DriverError> {
    Ok(Event::Profiles {
        request_token,
        profiles: storage.profiles().map_err(storage_error)?,
        folders: storage.profile_folders().map_err(storage_error)?,
    })
}

fn change_folder(
    storage: &mut Storage,
    change: FolderChange,
    request_token: u64,
) -> Result<Event, DriverError> {
    apply_folder_change(storage, change).map_err(storage_error)?;
    Ok(Event::ProfileFoldersChanged { request_token })
}

fn apply_folder_change(storage: &mut Storage, change: FolderChange) -> Result<(), StorageError> {
    match change {
        FolderChange::Save { id, name, profile } => {
            let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            storage.save_profile_folder(&id, &name)?;
            profile.map_or(Ok(()), |profile| {
                storage.move_profile_to_folder(&profile, Some(&id))
            })
        }
        FolderChange::Delete(id) => storage.delete_profile_folder(&id),
        FolderChange::Collapse { id, collapsed } => {
            storage.set_profile_folder_collapsed(&id, collapsed)
        }
        FolderChange::Move { profile, folder } => {
            storage.move_profile_to_folder(&profile, folder.as_deref())
        }
    }
}

pub(crate) fn prepare_credential_update(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    previous: Option<String>,
    update: CredentialUpdate,
) -> Result<(Option<String>, Option<String>), DriverError> {
    match update {
        CredentialUpdate::Keep => Ok((previous, None)),
        CredentialUpdate::Clear => Ok((None, None)),
        CredentialUpdate::Replace(secret) => {
            let reference = uuid::Uuid::new_v4().to_string();
            storage
                .queue_credential_cleanup(&reference)
                .map_err(storage_error)?;
            if let Err(error) = credentials.put(&reference, &secret) {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "a failed acknowledge only leaves the entry queued; cleanup retries it"
                )]
                let _ = storage.acknowledge_credential_cleanup(&reference);
                return Err(credential_error(error));
            }
            Ok((Some(reference.clone()), Some(reference)))
        }
    }
}

pub(crate) fn acknowledge_created_credentials(storage: &mut Storage, references: &[String]) {
    for reference in references {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a failed acknowledge only leaves the entry queued; cleanup retries it"
        )]
        let _ = storage.acknowledge_credential_cleanup(reference);
    }
}

pub(crate) fn discard_created_credentials(
    storage: &mut Storage,
    credentials: &dyn CredentialStore,
    references: &[String],
) {
    for reference in references {
        if credentials.delete(reference).is_ok() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a failed acknowledge only leaves the entry queued; cleanup retries it"
            )]
            let _ = storage.acknowledge_credential_cleanup(reference);
        }
    }
}
impl Engine {
    pub fn profile_list(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_profile(Command::List(token))
    }
    pub fn profile_save(&self, profile: ConnectionProfile, token: u64) -> Result<(), SubmitError> {
        self.profile_save_with_secret(profile, CredentialUpdate::Keep, token)
    }
    pub fn profile_save_with_secret(
        &self,
        profile: ConnectionProfile,
        update: CredentialUpdate,
        token: u64,
    ) -> Result<(), SubmitError> {
        if let CredentialUpdate::Replace(secret) = &update {
            validate_secret(secret)?;
        }
        self.profile_save_with_secrets(profile, CredentialUpdates::database(update), token)
    }
    pub fn profile_save_with_secrets(
        &self,
        mut profile: ConnectionProfile,
        mut updates: CredentialUpdates,
        token: u64,
    ) -> Result<(), SubmitError> {
        if matches!(&updates.database, CredentialUpdate::Replace(secret) if secret.expose().is_empty())
        {
            updates.database = CredentialUpdate::Clear;
        }
        profile.ssh_jump_credential_refs.clear();
        profile.ssh_private_key_ref = None;
        profile.ssh_jump_private_key_refs.clear();
        if !inline_target(&profile)
            && matches!(updates.ssh_private_key, CredentialUpdate::Replace(_))
        {
            return Err(SubmitError::InvalidInput);
        }
        if let CredentialUpdate::Replace(secret) = &updates.ssh_private_key {
            validate_private_key(secret)?;
        }
        let inline_ids = inline_hop_ids(&profile);
        let all_hop_ids: Vec<&str> = profile
            .configuration
            .ssh()
            .into_iter()
            .flat_map(|ssh| &ssh.options.jump_hosts)
            .filter_map(|hop| hop.id.as_deref())
            .collect();
        if updates.ssh_jump_private_keys.len() > 5
            || updates.ssh_jump_private_keys.iter().any(|(id, update)| {
                !all_hop_ids.contains(&id.as_str())
                    || (matches!(update, CredentialUpdate::Replace(_))
                        && !inline_ids.contains(&id.as_str()))
            })
        {
            return Err(SubmitError::InvalidInput);
        }
        for update in updates.ssh_jump_private_keys.values() {
            if let CredentialUpdate::Replace(secret) = update {
                validate_private_key(secret)?;
            }
        }
        let hop_ids = credential_hop_ids(&profile);
        if updates.ssh_jumps.len() > 5
            || updates
                .ssh_jumps
                .keys()
                .any(|id| !hop_ids.contains(&id.as_str()))
        {
            return Err(SubmitError::InvalidInput);
        }
        for update in updates.ssh_jumps.values() {
            if let CredentialUpdate::Replace(secret) = update {
                validate_secret(secret)?;
                if secret.expose().contains(['\0', '\r', '\n']) {
                    return Err(SubmitError::InvalidInput);
                }
            }
        }
        for update in [
            &updates.database,
            &updates.ssh,
            &updates.tls,
            &updates.proxy,
        ] {
            if let CredentialUpdate::Replace(secret) = update {
                validate_secret(secret)?;
            }
        }
        if let CredentialUpdate::Replace(secret) = &updates.proxy
            && let Some(proxy) = profile.configuration.proxy()
            && proxy.needs_password()
        {
            choscordb_driver_api::validate_socks_secret(proxy, Some(secret))
                .map_err(|_| SubmitError::InvalidInput)?;
        }
        self.submit_profile(Command::Save(Box::new(profile), updates, token))
    }
    pub fn profile_save_with_credential_policy(
        &self,
        profile: ConnectionProfile,
        updates: CredentialUpdates,
        save_credentials: bool,
        token: u64,
    ) -> Result<(), SubmitError> {
        if save_credentials {
            return self.profile_save_with_secrets(profile, updates, token);
        }
        let clear_hops = credential_hop_ids(&profile)
            .into_iter()
            .map(|id| (id.to_owned(), CredentialUpdate::Clear))
            .collect();
        let clear_inline_hops = inline_hop_ids(&profile)
            .into_iter()
            .map(|id| (id.to_owned(), CredentialUpdate::Clear))
            .collect();
        self.profile_save_with_secrets(
            profile,
            CredentialUpdates {
                database: CredentialUpdate::Clear,
                ssh: CredentialUpdate::Clear,
                ssh_private_key: CredentialUpdate::Clear,
                tls: CredentialUpdate::Clear,
                proxy: CredentialUpdate::Clear,
                ssh_jumps: clear_hops,
                ssh_jump_private_keys: clear_inline_hops,
            },
            token,
        )
    }
    pub fn profile_duplicate(
        &self,
        source: String,
        id: String,
        name: String,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_profile(Command::Duplicate(source, id, name, token))
    }
    pub fn profile_set_row_limit(
        &self,
        id: String,
        row_limit: u32,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_profile(Command::SetRowLimit(id, row_limit, token))
    }
    pub fn profile_delete(&self, id: String, token: u64) -> Result<(), SubmitError> {
        self.submit_profile(Command::Delete(id, token))
    }
    pub fn profile_undo_delete(&self, id: String, token: u64) -> Result<(), SubmitError> {
        self.submit_profile(Command::UndoDelete(id, token))
    }
    pub fn profile_change_folder(
        &self,
        change: FolderChange,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_profile(Command::Folder(change, token))
    }
    pub(crate) fn submit_profile(&self, command: Command) -> Result<(), SubmitError> {
        self.ensure_running()?;
        match &command {
            Command::Save(profile, _, _) => validate(profile)?,
            Command::Duplicate(source, id, name, _) => {
                bounded(source)?;
                bounded(id)?;
                bounded(name)?;
            }
            Command::Delete(id, _)
            | Command::UndoDelete(id, _)
            | Command::SetRowLimit(id, _, _) => bounded(id)?,
            Command::Folder(FolderChange::Save { id, name, profile }, _) => {
                bounded(name)?;
                for id in [id, profile].into_iter().flatten() {
                    bounded(id)?;
                }
            }
            Command::Folder(FolderChange::Delete(id) | FolderChange::Collapse { id, .. }, _) => {
                bounded(id)?;
            }
            Command::Folder(FolderChange::Move { profile, folder }, _) => {
                bounded(profile)?;
                folder.as_deref().map_or(Ok(()), bounded)?;
            }
            Command::Import(ImportCommand::Import(imports), _) => {
                for import in imports {
                    validate(&import.profile)?;
                    [&import.password, &import.ssh_secret]
                        .into_iter()
                        .flatten()
                        .try_for_each(validate_secret)?;
                }
            }
            Command::Import(ImportCommand::Undo(_), _)
            | Command::List(_)
            | Command::SavePassword(_)
            | Command::Resolve(..)
            | Command::Recovery(_)
            | Command::HistoryWrite(_)
            | Command::AssistantPolicy(_)
            | Command::MetadataCache(_) => {}
        }
        self.profiles.try_send(command).map_err(crate::map_send)
    }
    pub fn test_profile(
        &self,
        profile: ConnectionProfile,
        password: Option<Secret>,
        request_token: u64,
    ) -> Result<(), SubmitError> {
        self.test_profile_with_secrets(
            profile,
            ProfileSecrets {
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                database: password,
                ssh: None,
                tls: None,
                proxy: None,
            },
            request_token,
        )
    }
    pub fn test_profile_with_secrets(
        &self,
        mut profile: ConnectionProfile,
        secrets: ProfileSecrets,
        request_token: u64,
    ) -> Result<(), SubmitError> {
        self.ensure_running()?;
        prune_draft_hop_references(&mut profile);
        validate(&profile)?;
        validate_hop_secrets(&profile, &secrets.ssh_jumps)?;
        validate_inline_secrets(&profile, &secrets)?;
        for secret in [
            &secrets.database,
            &secrets.ssh,
            &secrets.tls,
            &secrets.proxy,
        ]
        .into_iter()
        .flatten()
        {
            validate_secret(secret)?;
        }
        let driver_id = profile.configuration.driver_id();
        let driver = self
            .drivers
            .get(driver_id)
            .cloned()
            .ok_or(SubmitError::UnknownDriver)?;
        let permit = self
            .profile_tests
            .clone()
            .try_acquire_owned()
            .map_err(|_| SubmitError::ResourceLimit)?;
        let events = self.events_tx.clone();
        let mut shutdown = self.shutdown.subscribe();
        let commands = self.profiles.clone();
        let test_timeout = connection_budget(&profile.configuration.connection_options(None, None));
        let references = CredentialReferences::from_profile(&profile);
        let read_only = profile.safety == choscordb_storage::SafetyLevel::ReadOnly;
        self.runtime.as_ref().ok_or(SubmitError::ShuttingDown)?.spawn(async move {
            let _permit = permit;
            let result = tokio::select! { biased;
                _ = shutdown.wait_for(|s| *s) => return,
                result = tokio::time::timeout(test_timeout, async {
                    let options = profile_options(&profile, secrets);
                    let options = tested_options(&commands, references, options).await?;
                    open_connection(driver.as_ref(), options, read_only)
                        .await?
                        .close()
                        .await
                }) => result.unwrap_or_else(|_| Err(DriverError::new(ErrorKind::Timeout, "Connection test timed out"))),
            };
            let event = match result { Ok(()) => Event::ProfileTested { request_token }, Err(error) => Event::ProfileFailed { request_token, error } };
            tokio::select! { biased;
                _ = shutdown.wait_for(|s| *s) => {},
                _ = events.send(event) => {},
            }
        });
        Ok(())
    }
}

async fn tested_options(
    commands: &mpsc::Sender<Command>,
    references: CredentialReferences,
    mut options: ConnectionOptions,
) -> Result<ConnectionOptions, DriverError> {
    open_own_tunnel(&mut options);
    resolve_options(commands, references, &mut options).await?;
    require_database_file(&options)?;
    Ok(options)
}

fn require_database_file(options: &ConnectionOptions) -> Result<(), DriverError> {
    let (ConnectionOptions::Sqlite { path, .. } | ConnectionOptions::Duckdb { path, .. }) = options
    else {
        return Ok(());
    };
    let named = path.to_str().is_none_or(|path| {
        !path.is_empty() && !path.starts_with(':') && !path.starts_with("file:")
    });
    if named && !path.exists() {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            format!(
                "{} does not exist. Check the path, or use Save & connect to create a new database.",
                path.display()
            ),
        ));
    }
    Ok(())
}

fn credential_hop_ids(profile: &ConnectionProfile) -> Vec<&str> {
    profile
        .configuration
        .ssh()
        .into_iter()
        .flat_map(|ssh| &ssh.options.jump_hosts)
        .filter(|hop| hop.authentication.uses_secret())
        .filter_map(|hop| hop.id.as_deref())
        .collect()
}
fn inline_target(profile: &ConnectionProfile) -> bool {
    profile.configuration.ssh().is_some_and(|ssh| {
        ssh.authentication == choscordb_driver_api::SshAuthentication::PublicKey
            && ssh.identity_source == choscordb_driver_api::SshIdentitySource::Inline
    })
}
fn inline_hop_ids(profile: &ConnectionProfile) -> Vec<&str> {
    profile
        .configuration
        .ssh()
        .into_iter()
        .flat_map(|ssh| &ssh.options.jump_hosts)
        .filter(|hop| {
            hop.authentication == choscordb_driver_api::SshJumpAuthentication::PublicKey
                && hop.identity_source == choscordb_driver_api::SshIdentitySource::Inline
        })
        .filter_map(|hop| hop.id.as_deref())
        .collect()
}
fn validate_private_key(key: &Secret) -> Result<(), SubmitError> {
    let value = key.expose();
    if value.trim().is_empty() || value.len() > MAX_SECRET_BYTES || value.contains('\0') {
        Err(SubmitError::InvalidInput)
    } else {
        Ok(())
    }
}
fn prune_draft_hop_references(profile: &mut ConnectionProfile) {
    let active = credential_hop_ids(profile)
        .into_iter()
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>();
    profile
        .ssh_jump_credential_refs
        .retain(|id, _| active.contains(id));
    let inline = inline_hop_ids(profile)
        .into_iter()
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>();
    profile
        .ssh_jump_private_key_refs
        .retain(|id, _| inline.contains(id));
    if !inline_target(profile) {
        profile.ssh_private_key_ref = None;
    }
}

fn validate_hop_secrets(
    profile: &ConnectionProfile,
    secrets: &std::collections::BTreeMap<String, Secret>,
) -> Result<(), SubmitError> {
    if secrets.len() > 5 {
        return Err(SubmitError::InvalidInput);
    }
    let Some(ssh) = profile.configuration.ssh() else {
        return Ok(());
    };
    for (id, secret) in secrets {
        let hop = ssh
            .options
            .jump_hosts
            .iter()
            .find(|hop| hop.id.as_deref() == Some(id));
        let Some(hop) = hop else {
            return Err(SubmitError::InvalidInput);
        };
        if hop.authentication.uses_secret() {
            validate_secret(secret)?;
            if secret.expose().contains(['\0', '\r', '\n']) {
                return Err(SubmitError::InvalidInput);
            }
        }
    }
    Ok(())
}
fn validate_inline_secrets(
    profile: &ConnectionProfile,
    secrets: &ProfileSecrets,
) -> Result<(), SubmitError> {
    if secrets.ssh_jump_private_keys.len() > 5 {
        return Err(SubmitError::InvalidInput);
    }
    if inline_target(profile)
        && let Some(key) = &secrets.ssh_private_key
    {
        validate_private_key(key)?;
    }
    let Some(ssh) = profile.configuration.ssh() else {
        return Ok(());
    };
    for (id, key) in &secrets.ssh_jump_private_keys {
        let Some(hop) = ssh
            .options
            .jump_hosts
            .iter()
            .find(|hop| hop.id.as_deref() == Some(id))
        else {
            return Err(SubmitError::InvalidInput);
        };
        if hop.authentication == choscordb_driver_api::SshJumpAuthentication::PublicKey
            && hop.identity_source == choscordb_driver_api::SshIdentitySource::Inline
        {
            validate_private_key(key)?;
        }
    }
    Ok(())
}

fn validate(profile: &ConnectionProfile) -> Result<(), SubmitError> {
    profile.validate().map_err(|error| match error {
        StorageError::ResourceLimit => SubmitError::ResourceLimit,
        _ => SubmitError::InvalidInput,
    })
}
fn bounded(value: &str) -> Result<(), SubmitError> {
    if value.is_empty() || value.contains('\0') {
        return Err(SubmitError::InvalidInput);
    }
    if value.len() > choscordb_storage::MAX_PROFILE_BYTES {
        return Err(SubmitError::ResourceLimit);
    }
    Ok(())
}

fn validate_connection_request(
    profile: &mut ConnectionProfile,
    secrets: &ProfileSecrets,
) -> Result<(), SubmitError> {
    prune_draft_hop_references(profile);
    validate(profile)?;
    validate_hop_secrets(profile, &secrets.ssh_jumps)?;
    validate_inline_secrets(profile, secrets)?;
    [
        &secrets.database,
        &secrets.ssh,
        &secrets.tls,
        &secrets.proxy,
    ]
    .into_iter()
    .flatten()
    .try_for_each(validate_secret)
}
fn validate_secret(secret: &Secret) -> Result<(), SubmitError> {
    if secret.expose().len() > 16 * 1024 {
        Err(SubmitError::ResourceLimit)
    } else {
        Ok(())
    }
}
pub(super) async fn resolve(
    commands: &mpsc::Sender<Command>,
    reference: Option<String>,
    password: Option<Secret>,
) -> Result<Option<Secret>, DriverError> {
    if password.is_some() || reference.is_none() {
        return Ok(password);
    }
    let (reply, response) = oneshot::channel();
    commands
        .try_send(Command::Resolve(reference.unwrap(), reply))
        .map_err(|_| {
            DriverError::new(
                ErrorKind::ResourceLimit,
                "Credential worker is busy or unavailable",
            )
        })?;
    response
        .await
        .map_err(|_| DriverError::new(ErrorKind::Io, "Credential worker stopped"))?
        .map(Some)
}
fn open_own_tunnel(options: &mut ConnectionOptions) {
    if let Some(ssh) = options
        .server_settings()
        .and_then(|server| server.ssh.as_mut())
    {
        ssh.options.share_tunnels = false;
    }
}

fn profile_options(profile: &ConnectionProfile, secrets: ProfileSecrets) -> ConnectionOptions {
    let mut options = profile
        .configuration
        .connection_options(secrets.database, secrets.ssh);
    if let Some(server) = options.server_settings() {
        if let Some(identity) = server.tls_identity {
            identity.password = secrets.tls;
        }
        *server.proxy_secret = secrets.proxy;
        *server.ssh_jump_secrets = secrets.ssh_jumps;
        *server.ssh_private_key = secrets.ssh_private_key;
        *server.ssh_jump_private_keys = secrets.ssh_jump_private_keys;
    }
    options
}

#[derive(Clone)]
struct CredentialReferences {
    database: Option<String>,
    ssh: Option<String>,
    ssh_private_key: Option<String>,
    tls: Option<String>,
    proxy: Option<String>,
    ssh_jumps: std::collections::BTreeMap<String, String>,
    ssh_jump_private_keys: std::collections::BTreeMap<String, String>,
}
impl CredentialReferences {
    fn from_profile(profile: &ConnectionProfile) -> Self {
        Self {
            database: profile.credential_ref.clone(),
            ssh: profile.ssh_credential_ref.clone(),
            ssh_private_key: profile.ssh_private_key_ref.clone(),
            tls: profile.tls_credential_ref.clone(),
            proxy: profile.proxy_credential_ref.clone(),
            ssh_jumps: profile.ssh_jump_credential_refs.clone(),
            ssh_jump_private_keys: profile.ssh_jump_private_key_refs.clone(),
        }
    }
}
async fn resolve_hops(
    commands: &mpsc::Sender<Command>,
    references: &std::collections::BTreeMap<String, String>,
    active: std::collections::BTreeSet<String>,
    secrets: &mut std::collections::BTreeMap<String, Secret>,
) -> Result<(), DriverError> {
    secrets.retain(|id, _| active.contains(id));
    for id in active {
        let transient = secrets.remove(&id);
        if let Some(secret) = resolve(commands, references.get(&id).cloned(), transient).await? {
            secrets.insert(id, secret);
        }
    }
    Ok(())
}

async fn resolve_options(
    commands: &mpsc::Sender<Command>,
    references: CredentialReferences,
    options: &mut ConnectionOptions,
) -> Result<(), DriverError> {
    if let Some(ServerSettings {
        password,
        ssh_secret,
        ssh_private_key,
        ssh_jump_secrets,
        ssh_jump_private_keys,
        ssh,
        tls,
        tls_identity,
        proxy,
        proxy_secret,
    }) = options.server_settings()
    {
        let transient_password = password.take();
        *password = if transient_password
            .as_ref()
            .is_some_and(|secret| secret.expose().is_empty())
        {
            None
        } else {
            resolve(commands, references.database, transient_password)
                .await?
                .filter(|secret| !secret.expose().is_empty())
        };
        *ssh_secret = if ssh.as_ref().is_some_and(|settings| {
            settings.authentication != choscordb_driver_api::SshAuthentication::Agent
        }) {
            resolve(commands, references.ssh, ssh_secret.take()).await?
        } else {
            None
        };
        *ssh_private_key = if ssh.as_ref().is_some_and(|settings| {
            settings.authentication == choscordb_driver_api::SshAuthentication::PublicKey
                && settings.identity_source == choscordb_driver_api::SshIdentitySource::Inline
        }) {
            resolve(commands, references.ssh_private_key, ssh_private_key.take()).await?
        } else {
            None
        };
        if let Some(settings) = ssh {
            let active: std::collections::BTreeSet<_> = settings
                .options
                .jump_hosts
                .iter()
                .filter(|hop| hop.authentication.uses_secret())
                .filter_map(|hop| hop.id.as_ref())
                .cloned()
                .collect();
            resolve_hops(commands, &references.ssh_jumps, active, ssh_jump_secrets).await?;
            let inline: std::collections::BTreeSet<_> = settings
                .options
                .jump_hosts
                .iter()
                .filter(|hop| {
                    hop.authentication == choscordb_driver_api::SshJumpAuthentication::PublicKey
                        && hop.identity_source == choscordb_driver_api::SshIdentitySource::Inline
                })
                .filter_map(|hop| hop.id.as_ref())
                .cloned()
                .collect();
            resolve_hops(
                commands,
                &references.ssh_jump_private_keys,
                inline,
                ssh_jump_private_keys,
            )
            .await?;
        } else {
            ssh_jump_secrets.clear();
            ssh_jump_private_keys.clear();
        }
        *proxy_secret = if proxy
            .as_ref()
            .is_some_and(|settings| settings.needs_password())
        {
            resolve(commands, references.proxy, proxy_secret.take()).await?
        } else {
            None
        };
        if *tls != choscordb_driver_api::TlsMode::Disable {
            if let Some(identity) = tls_identity {
                identity.password =
                    resolve(commands, references.tls, identity.password.take()).await?;
            }
        } else {
            *tls_identity = None;
        }
    }
    Ok(())
}

fn connection_budget(options: &ConnectionOptions) -> Duration {
    options.connect_timeout() + Duration::from_secs(5)
}

pub(crate) struct ProfileBackup {
    pub(crate) read_only: bool,
    target: std::sync::Mutex<Option<crate::BackupTarget>>,
}
impl ProfileBackup {
    fn record(&self, options: &ConnectionOptions) -> Result<(), DriverError> {
        *self.target.lock().map_err(|_| backup_slot_error())? =
            Some(crate::BackupTarget::from_options(options));
        Ok(())
    }
    pub(crate) fn snapshot(&self) -> Result<Option<crate::BackupTarget>, DriverError> {
        Ok(self.target.lock().map_err(|_| backup_slot_error())?.clone())
    }
    pub(crate) fn restore(&self, target: Option<crate::BackupTarget>) -> Result<(), DriverError> {
        *self.target.lock().map_err(|_| backup_slot_error())? = target;
        Ok(())
    }
    pub(crate) fn target(&self) -> Result<crate::BackupTarget, DriverError> {
        self.target
            .lock()
            .map_err(|_| backup_slot_error())?
            .clone()
            .ok_or_else(|| {
                DriverError::new(
                    ErrorKind::Disconnected,
                    "Connect to the database before a backup or restore.",
                )
            })
    }
}
fn backup_slot_error() -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        "The connection details for the backup are not available.",
    )
}
struct ProfileDriver {
    inner: Arc<dyn DatabaseDriver>,
    commands: mpsc::Sender<Command>,
    references: CredentialReferences,
    read_only: bool,
    backup: Arc<ProfileBackup>,
}
#[async_trait::async_trait]
impl DatabaseDriver for ProfileDriver {
    fn id(&self) -> &'static str {
        self.inner.id()
    }
    fn capabilities(&self) -> DriverCapabilities {
        self.inner.capabilities()
    }
    fn search_dialect(&self) -> Option<&'static dyn choscordb_driver_api::SearchDialect> {
        self.inner.search_dialect()
    }
    fn measured_plan_format(&self) -> Option<MeasuredPlanFormat> {
        self.inner.measured_plan_format()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        self.connect_options(options).await
    }
}
async fn open_connection(
    driver: &dyn DatabaseDriver,
    mut options: ConnectionOptions,
    read_only: bool,
) -> choscordb_driver_api::Result<Box<dyn Connection>> {
    let opens_read_only = read_only && options.require_read_only();
    let mut connection = choscordb_driver_api::with_ssh_reason(driver.connect(options)).await?;
    if read_only && !opens_read_only {
        lock_read_only(connection.as_mut()).await?;
    }
    Ok(connection)
}
pub(crate) async fn open_for_assistant(
    commands: &mpsc::Sender<Command>,
    driver: &dyn DatabaseDriver,
    profile: &ConnectionProfile,
    read_only: bool,
) -> Result<Opened, DriverError> {
    let mut options = profile_options(profile, ProfileSecrets::default());
    let budget = connection_budget(&options);
    let opens_read_only = read_only && options.require_read_only();
    tokio::time::timeout(budget, async {
        resolve_options(
            commands,
            CredentialReferences::from_profile(profile),
            &mut options,
        )
        .await?;
        let mut connection = driver.connect_confined(options).await?;
        if read_only && !opens_read_only {
            if connection.read_only_session_sql().is_none() {
                return Ok(Opened::CannotLock);
            }
            lock_read_only(connection.as_mut()).await?;
        }
        let sql_mode = connection.sql_mode().await?.unwrap_or_default();
        Ok(Opened::Ready(connection, sql_mode))
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Timeout, "The connection did not open in time."))?
}
async fn lock_read_only(connection: &mut dyn Connection) -> choscordb_driver_api::Result<()> {
    let sql = connection.read_only_session_sql().ok_or_else(|| {
        DriverError::new(
            ErrorKind::Unsupported,
            "This server cannot open a read-only connection. Choose another safety level.",
        )
    })?;
    let mut cursor = connection
        .execute(sql, choscordb_driver_api::QueryOptions::default())
        .await?;
    while cursor
        .fetch_page(choscordb_driver_api::PageSize::new(100)?)
        .await?
        .has_more
    {}
    Ok(())
}
impl ProfileDriver {
    async fn connect_options(
        &self,
        mut options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        let budget = connection_budget(&options);
        tokio::time::timeout(budget, async {
            resolve_options(&self.commands, self.references.clone(), &mut options).await?;
            self.backup.record(&options)?;
            open_connection(self.inner.as_ref(), options, self.read_only).await
        })
        .await
        .map_err(|_| {
            DriverError::new(
                ErrorKind::Timeout,
                "Connection timed out while preparing credentials or transport",
            )
        })?
    }
}
impl Engine {
    pub fn connect_profile(
        &mut self,
        profile: ConnectionProfile,
        password: Option<Secret>,
    ) -> Result<ConnectionId, SubmitError> {
        self.connect_profile_with_secrets(
            profile,
            ProfileSecrets {
                ssh_private_key: None,
                ssh_jump_private_keys: Default::default(),
                ssh_jumps: Default::default(),
                database: password,
                ssh: None,
                tls: None,
                proxy: None,
            },
        )
    }
    pub fn connect_profile_with_secrets(
        &mut self,
        mut profile: ConnectionProfile,
        secrets: ProfileSecrets,
    ) -> Result<ConnectionId, SubmitError> {
        self.ensure_running()?;
        validate_connection_request(&mut profile, &secrets)?;
        let id = profile.configuration.driver_id();
        let inner = self
            .drivers
            .get(id)
            .cloned()
            .ok_or(SubmitError::UnknownDriver)?;
        let read_only = profile.safety == choscordb_storage::SafetyLevel::ReadOnly;
        let backup = Arc::new(ProfileBackup {
            read_only,
            target: std::sync::Mutex::new(None),
        });
        let driver = Arc::new(ProfileDriver {
            inner,
            commands: self.profiles.clone(),
            references: CredentialReferences::from_profile(&profile),
            read_only,
            backup: Arc::clone(&backup),
        });
        let entered = secrets.copied();
        let connection = self.connect_driver_with_timeout(
            driver,
            profile_options(&profile, secrets),
            Some(connection_budget(
                &profile.configuration.connection_options(None, None),
            )),
        )?;
        self.connection_profiles.insert(connection, profile.id);
        self.profile_backups.insert(connection, backup);
        self.session_secrets.insert(connection, entered);
        Ok(connection)
    }
    pub fn switch_profile_database(
        &mut self,
        connection: ConnectionId,
        mut profile: ConnectionProfile,
        secrets: ProfileSecrets,
        request_token: u64,
    ) -> Result<(), SubmitError> {
        if self.connection_profiles.get(&connection) != Some(&profile.id) {
            return Err(SubmitError::InvalidInput);
        }
        let secrets = match self.session_secrets.get(&connection) {
            Some(entered) => secrets.or_entered(entered),
            None => secrets,
        };
        validate_connection_request(&mut profile, &secrets)?;
        self.submit_database_switch(
            connection,
            profile_options(&profile, secrets),
            self.profile_backups.get(&connection).cloned(),
            request_token,
        )
    }
}

fn open_storage(path: Option<PathBuf>) -> Opening {
    match path {
        None => Storage::in_memory().map(|storage| (storage, None)),
        Some(path) => {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(StorageError::PrivateFile)?;
            }
            let storage = Storage::open(&path)?;
            let path = std::fs::canonicalize(path).map_err(StorageError::PrivateFile)?;
            let mut name = path
                .file_name()
                .ok_or(StorageError::PrivateFile(
                    std::io::ErrorKind::InvalidFilename.into(),
                ))?
                .to_os_string();
            name.push(".credentials.lock");
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path.with_file_name(name))
                .map_err(StorageError::PrivateFile)?;
            Ok((storage, Some(lock)))
        }
    }
}
struct LockGuard<'a>(&'a std::fs::File);
impl Drop for LockGuard<'_> {
    fn drop(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "drop cannot report; closing the file releases the lock"
        )]
        let _ = fs2::FileExt::unlock(self.0);
    }
}
fn acquire_lock<'a>(
    file: Option<&'a std::fs::File>,
    shutdown: &watch::Receiver<bool>,
) -> Result<Option<LockGuard<'a>>, DriverError> {
    let Some(file) = file else {
        return Ok(None);
    };
    loop {
        if *shutdown.borrow() {
            return Err(DriverError::new(ErrorKind::Io, "Credential worker stopped"));
        }
        match fs2::FileExt::try_lock_exclusive(file) {
            Ok(()) => return Ok(Some(LockGuard(file))),
            Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(_) => {
                return Err(DriverError::new(
                    ErrorKind::Io,
                    "Could not lock connection credentials",
                ));
            }
        }
    }
}
