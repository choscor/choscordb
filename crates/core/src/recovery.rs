use crate::{
    EditorDocument, Engine, Event, HistoryEntry, HistoryPolicy, SubmitError, WorkspaceUpdate,
};
use choscordb_driver_api::{DriverError, ErrorKind};
use choscordb_storage::{Storage, StorageError};

pub(crate) enum Command {
    AppearanceLayout(u64),
    SetAppearanceLayout(crate::AppearanceLayout, u64),
    ResetAppearanceLayout(u64),
    QueryPreferences(Option<crate::QueryPreferences>, u64),
    AssistantPreferences(Option<crate::AssistantPreferences>, u64),
    EditorPreferences(u64),
    SetEditorPreferences(crate::EditorPreferences, u64),
    Flush(u64),
    Save(Vec<EditorDocument>, u64),
    SaveTabs(WorkspaceUpdate, u64),
    Restore(u64),
    RestoreTabs(u64),
    List(u32, u32, u64),
    Search(String, u32, u64, u64),
    Clear(u64),
    Policy(u64),
    SetPolicy(HistoryPolicy, u64),
    Record(HistoryEntry, u64),
    ResultColumns(String, u64),
    SetResultColumns(String, Vec<String>, u64),
}
impl Command {
    pub(crate) fn changes_assistant_policy(&self) -> bool {
        matches!(self, Self::AssistantPreferences(Some(_), _))
    }
    pub(crate) fn token(&self) -> u64 {
        match self {
            Self::AppearanceLayout(t)
            | Self::SetAppearanceLayout(_, t)
            | Self::ResetAppearanceLayout(t)
            | Self::QueryPreferences(_, t)
            | Self::AssistantPreferences(_, t)
            | Self::EditorPreferences(t)
            | Self::SetEditorPreferences(_, t)
            | Self::Flush(t)
            | Self::Save(_, t)
            | Self::SaveTabs(_, t)
            | Self::Restore(t)
            | Self::RestoreTabs(t)
            | Self::List(_, _, t)
            | Self::Search(_, _, _, t)
            | Self::Clear(t)
            | Self::Policy(t)
            | Self::SetPolicy(_, t)
            | Self::Record(_, t)
            | Self::ResultColumns(_, t)
            | Self::SetResultColumns(_, _, t) => *t,
        }
    }
}
pub const MAX_WAITING_RECOVERY_REQUESTS: usize = 8;
const MAX_WAITING_RECOVERY_BYTES: usize = 2 * choscordb_storage::MAX_COLLECTION_BYTES;

#[derive(Default)]
pub(crate) struct Queue {
    in_flight: bool,
    waiting: std::collections::VecDeque<(Command, usize)>,
    bytes: usize,
    failed: std::collections::VecDeque<Event>,
}
fn invalid(error: StorageError) -> SubmitError {
    match error {
        StorageError::ResourceLimit => SubmitError::ResourceLimit,
        _ => SubmitError::InvalidInput,
    }
}
fn failure(error: StorageError) -> DriverError {
    match error {
        StorageError::StaleHistoryCursor => {
            return DriverError::new(
                ErrorKind::InvalidInput,
                "Saved history changed while searching; retry the search",
            );
        }
        StorageError::CorruptAppearance => {
            return DriverError::new(
                ErrorKind::InvalidInput,
                "Stored appearance and layout settings are corrupt",
            );
        }
        StorageError::UnsupportedAppearanceVersion(version) => {
            return DriverError::new(
                ErrorKind::Unsupported,
                format!("Stored appearance and layout preference version {version} is unsupported"),
            );
        }
        StorageError::InvalidAppearance => {
            return DriverError::new(
                ErrorKind::InvalidInput,
                "Appearance and layout settings are invalid",
            );
        }
        StorageError::InvalidColumnLayout => {
            return DriverError::new(ErrorKind::InvalidInput, "Hidden result columns are invalid");
        }
        _ => {}
    }
    let kind = match error {
        StorageError::ResourceLimit => ErrorKind::ResourceLimit,
        StorageError::InvalidQueryPreferences
        | StorageError::InvalidDocument
        | StorageError::InvalidRetention
        | StorageError::InvalidPreferences => ErrorKind::InvalidInput,
        _ => ErrorKind::Io,
    };
    DriverError::new(
        kind,
        error.describe("Could not save or read the workspace, settings or history."),
    )
}
fn query_preferences(
    storage: &mut Storage,
    change: Option<crate::QueryPreferences>,
    request_token: u64,
) -> Result<Event, StorageError> {
    if let Some(preferences) = &change {
        storage.set_query_preferences(preferences)?;
    }
    Ok(Event::QueryPreferences {
        request_token,
        preferences: change.map_or_else(|| storage.query_preferences(), Ok)?,
    })
}
fn assistant_preferences(
    storage: &mut Storage,
    change: Option<crate::AssistantPreferences>,
    request_token: u64,
) -> Result<Event, StorageError> {
    if let Some(preferences) = change {
        storage.set_assistant_preferences(preferences)?;
    }
    Ok(Event::Assistant(crate::AssistantNotice::Preferences {
        request_token,
        preferences: change.map_or_else(|| storage.assistant_preferences(), Ok)?,
    }))
}
pub(crate) fn execute(storage: &mut Storage, command: Command) -> Result<Event, DriverError> {
    let request_token = command.token();
    Ok(match command {
        Command::AppearanceLayout(_) => Event::AppearanceLayout {
            request_token,
            appearance: storage.appearance_layout().map_err(failure)?,
        },
        Command::SetAppearanceLayout(appearance, _) => {
            storage
                .set_appearance_layout(&appearance)
                .map_err(failure)?;
            Event::AppearanceLayout {
                request_token,
                appearance: Some(appearance),
            }
        }
        Command::ResetAppearanceLayout(_) => {
            storage.reset_appearance_layout().map_err(failure)?;
            Event::AppearanceLayout {
                request_token,
                appearance: None,
            }
        }
        Command::QueryPreferences(change, _) => {
            query_preferences(storage, change, request_token).map_err(failure)?
        }
        Command::AssistantPreferences(change, _) => {
            assistant_preferences(storage, change, request_token).map_err(failure)?
        }
        Command::EditorPreferences(_) => Event::EditorPreferences {
            request_token,
            preferences: storage.editor_preferences().map_err(failure)?,
        },
        Command::SetEditorPreferences(preferences, _) => {
            storage
                .set_editor_preferences(&preferences)
                .map_err(failure)?;
            Event::EditorPreferences {
                request_token,
                preferences,
            }
        }
        Command::Flush(_) => Event::HistoryFlushed { request_token },
        Command::Save(documents, _) => {
            storage.save_workspace(&documents).map_err(failure)?;
            Event::WorkspaceSaved { request_token }
        }
        Command::SaveTabs(update, _) => {
            storage.update_workspace_tabs(update).map_err(failure)?;
            Event::WorkspaceSaved { request_token }
        }
        Command::Restore(_) => Event::WorkspaceRestored {
            request_token,
            documents: storage.restore_workspace().map_err(failure)?,
        },
        Command::RestoreTabs(_) => Event::WorkspaceTabsRestored {
            request_token,
            snapshot: storage.restore_workspace_tabs().map_err(failure)?,
        },
        Command::List(limit, offset, _) => Event::HistoryListed {
            request_token,
            entries: storage.history(limit, offset).map_err(failure)?,
        },
        Command::Search(query, limit, offset, _) => {
            let result = storage
                .search_history(&query, limit, offset)
                .map_err(failure)?;
            Event::HistorySearched {
                request_token,
                entries: result.entries,
                incomplete: result.incomplete,
                next_offset: result.next_offset,
            }
        }
        Command::Clear(_) => {
            storage.clear_history().map_err(failure)?;
            Event::HistoryCleared { request_token }
        }
        Command::Policy(_) => Event::HistoryPolicy {
            request_token,
            policy: storage.history_policy().map_err(failure)?,
        },
        Command::SetPolicy(policy, _) => {
            storage
                .set_history_policy(policy.clone())
                .map_err(failure)?;
            Event::HistoryPolicy {
                request_token,
                policy,
            }
        }
        Command::ResultColumns(context, _) => Event::ResultColumns {
            request_token,
            hidden: storage.hidden_result_columns(&context).map_err(failure)?,
            context,
        },
        Command::SetResultColumns(context, hidden, _) => {
            storage
                .set_hidden_result_columns(&context, &hidden)
                .map_err(failure)?;
            Event::ResultColumns {
                request_token,
                context,
                hidden,
            }
        }
        Command::Record(entry, _) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                .min(i64::MAX as u64) as i64;
            Event::HistoryRecorded {
                request_token,
                recorded: storage.record_history(&entry, now).map_err(failure)?,
            }
        }
    })
}
impl Engine {
    pub fn appearance_layout_get(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::AppearanceLayout(token))
    }
    pub fn appearance_layout_set(
        &self,
        appearance: crate::AppearanceLayout,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::SetAppearanceLayout(appearance, token))
    }
    pub fn appearance_layout_reset(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::ResetAppearanceLayout(token))
    }

    pub fn query_preferences_get(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::QueryPreferences(None, token))
    }
    pub fn query_preferences_set(
        &self,
        preferences: crate::QueryPreferences,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::QueryPreferences(Some(preferences), token))
    }

    pub fn assistant_preferences_get(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::AssistantPreferences(None, token))
    }
    pub fn assistant_preferences_set(
        &self,
        preferences: crate::AssistantPreferences,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::AssistantPreferences(Some(preferences), token))
    }

    pub fn editor_preferences_get(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::EditorPreferences(token))
    }
    pub fn editor_preferences_set(
        &self,
        preferences: crate::EditorPreferences,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::SetEditorPreferences(preferences, token))
    }

    pub fn result_columns_get(&self, context: String, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::ResultColumns(context, token))
    }
    pub fn result_columns_set(
        &self,
        context: String,
        hidden: Vec<String>,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::SetResultColumns(context, hidden, token))
    }

    pub fn history_flush(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Flush(token))
    }
    fn submit_recovery(&self, command: Command) -> Result<(), SubmitError> {
        self.ensure_running()?;
        let cost = match &command {
            Command::SetAppearanceLayout(appearance, _) => appearance.validate().map(|()| 0),
            Command::QueryPreferences(Some(preferences), _) => preferences.validate().map(|()| 0),
            Command::SetEditorPreferences(preferences, _) => preferences.validate().map(|()| 0),
            Command::Save(documents, _) => choscordb_storage::validate_workspace(documents),
            Command::SaveTabs(update, _) => choscordb_storage::validate_workspace_update(update),
            Command::List(limit, offset, _) => {
                choscordb_storage::validate_history_page(*limit, *offset).map(|()| 0)
            }
            Command::Search(query, limit, offset, _) => {
                choscordb_storage::validate_history_search(query, *limit, *offset)
                    .map(|()| query.len())
            }
            Command::SetPolicy(policy, _) => policy.validate().map(|()| 0),
            Command::Record(entry, _) => entry.validate().map(|()| 0),
            Command::ResultColumns(context, _) => {
                choscordb_storage::validate_hidden_result_columns(context, &[])
                    .map(|()| context.len())
            }
            Command::SetResultColumns(context, hidden, _) => {
                choscordb_storage::validate_hidden_result_columns(context, hidden)
                    .map(|()| context.len() + hidden.iter().map(String::len).sum::<usize>())
            }
            _ => Ok(0),
        }
        .map_err(invalid)?;
        let mut queue = self.recovery_queue();
        if queue.in_flight {
            if queue.waiting.len() >= MAX_WAITING_RECOVERY_REQUESTS
                || cost > MAX_WAITING_RECOVERY_BYTES - queue.bytes
            {
                return Err(SubmitError::QueueFull);
            }
            queue.bytes += cost;
            queue.waiting.push_back((command, cost));
            return Ok(());
        }
        self.profiles
            .try_send(crate::profiles::Command::Recovery(command))
            .map_err(crate::map_send)?;
        queue.in_flight = true;
        Ok(())
    }
    fn recovery_queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.recovery
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(crate) fn advance_recovery(&self) {
        let mut queue = self.recovery_queue();
        while let Some((command, cost)) = queue.waiting.pop_front() {
            queue.bytes -= cost;
            let request_token = command.token();
            match self
                .profiles
                .try_send(crate::profiles::Command::Recovery(command))
            {
                Ok(()) => return,
                Err(error) => queue.failed.push_back(Event::RecoveryFailed {
                    request_token,
                    error: DriverError::new(
                        ErrorKind::Disconnected,
                        crate::map_send(error).to_string(),
                    ),
                }),
            }
        }
        queue.in_flight = false;
    }
    pub(crate) fn take_recovery_failure(&self) -> Option<Event> {
        self.recovery_queue().failed.pop_front()
    }
    pub fn workspace_save(
        &self,
        documents: Vec<EditorDocument>,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Save(documents, token))
    }
    pub fn workspace_restore(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Restore(token))
    }
    pub fn workspace_tabs_save(
        &self,
        update: WorkspaceUpdate,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::SaveTabs(update, token))
    }
    pub fn workspace_tabs_restore(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::RestoreTabs(token))
    }
    pub fn history_list(&self, limit: u32, offset: u32, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::List(limit, offset, token))
    }
    pub fn history_search(
        &self,
        query: String,
        limit: u32,
        offset: u64,
        token: u64,
    ) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Search(query, limit, offset, token))
    }
    pub fn history_clear(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Clear(token))
    }
    pub fn history_policy_get(&self, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Policy(token))
    }
    pub fn history_policy_set(&self, policy: HistoryPolicy, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::SetPolicy(policy, token))
    }
    pub fn history_record(&self, entry: HistoryEntry, token: u64) -> Result<(), SubmitError> {
        self.submit_recovery(Command::Record(entry, token))
    }
}

pub fn new_document_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectTabOwner {
    Profile(String),
    Session(u64),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectTabContext {
    pub owner: ObjectTabOwner,
    pub database: Option<String>,
}

const TAB_DATABASE: char = '\u{1f}';

pub fn object_tab_context(profile_id: &str, connection: u64, database: Option<&str>) -> String {
    let owner = if profile_id.is_empty() {
        format!("session:{connection}")
    } else {
        format!("profile:{profile_id}")
    };
    match database {
        Some(database) => format!("{owner}{TAB_DATABASE}{database}"),
        None => owner,
    }
}

pub fn parse_object_tab_context(context: &str) -> ObjectTabContext {
    let (owner, database) = match context.split_once(TAB_DATABASE) {
        Some((owner, database)) => (owner, Some(database.to_owned())),
        None => (context, None),
    };
    let owner = match owner.strip_prefix("profile:") {
        Some(profile) if !profile.is_empty() => ObjectTabOwner::Profile(profile.into()),
        _ => owner
            .strip_prefix("session:")
            .and_then(|connection| connection.parse().ok())
            .map_or(ObjectTabOwner::Unknown, ObjectTabOwner::Session),
    };
    ObjectTabContext { owner, database }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectTabPlace {
    Here,
    OtherDatabase,
    OtherConnection,
}

pub fn object_tab_place(tab: &str, connection: &str) -> ObjectTabPlace {
    let tab = parse_object_tab_context(tab);
    let connection = parse_object_tab_context(connection);
    if tab.owner != connection.owner || tab.owner == ObjectTabOwner::Unknown {
        ObjectTabPlace::OtherConnection
    } else if tab.database.is_none() || tab.database == connection.database {
        ObjectTabPlace::Here
    } else {
        ObjectTabPlace::OtherDatabase
    }
}

pub fn database_label(database: &str) -> &str {
    database
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(database)
}

pub fn other_database_note(database: &str, changes_kept: bool) -> String {
    let name = database_label(database);
    let kept = if changes_kept {
        " Your changes are kept."
    } else {
        ""
    };
    format!(
        "This object is in the database {name}.\nThe connection now uses another database.{kept}"
    )
}
