use crate::random::Random;
use choscordb_core::{
    ConnectionProfile, CredentialUpdate, EditorDocument, Engine, EngineConfig, Event, HistoryEntry,
    HistoryStatus, ObjectTab, ProfileConfiguration, QueryPreferences, WorkspaceSnapshot,
    WorkspaceTab, WorkspaceTabUpdate, WorkspaceUpdate,
};
use choscordb_credentials::{CredentialError, CredentialStore};
use choscordb_driver_api::Secret;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const STEPS: usize = 14;
const EVENT_LIMIT: Duration = Duration::from_secs(30);

pub struct FileCredentials(PathBuf);

impl FileCredentials {
    pub fn new(folder: &Path) -> std::io::Result<Self> {
        let folder = folder.join("credentials");
        std::fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }

    pub fn references(&self) -> std::io::Result<BTreeSet<String>> {
        std::fs::read_dir(&self.0)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect()
    }
}

impl CredentialStore for FileCredentials {
    fn get(&self, reference: &str) -> Result<Secret, CredentialError> {
        std::fs::read_to_string(self.0.join(reference))
            .map(Secret::new)
            .map_err(|_| CredentialError::Unavailable)
    }
    fn put(&self, reference: &str, secret: &Secret) -> Result<(), CredentialError> {
        std::fs::write(self.0.join(reference), secret.expose())
            .map_err(|_| CredentialError::Unavailable)
    }
    fn delete(&self, reference: &str) -> Result<(), CredentialError> {
        match std::fs::remove_file(self.0.join(reference)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(CredentialError::Unavailable)
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Step {
    Tabs(WorkspaceSnapshot),
    Profile(Box<ConnectionProfile>, SecretChange),
    Duplicate { source: String, id: String },
    Delete(String),
    Preferences(QueryPreferences),
    History(String),
}

#[derive(Clone, Debug)]
pub enum SecretChange {
    Keep,
    Clear,
    Replace(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub workspace: WorkspaceSnapshot,
    pub profiles: BTreeMap<String, (ConnectionProfile, Option<String>)>,
    pub preferences: QueryPreferences,
    pub history: BTreeSet<String>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            workspace: WorkspaceSnapshot {
                tabs: Vec::new(),
                active_index: 0,
            },
            profiles: BTreeMap::new(),
            preferences: QueryPreferences::default(),
            history: BTreeSet::new(),
        }
    }
}

impl Saved {
    pub fn after(&self, step: &Step) -> Option<Self> {
        let mut next = self.clone();
        match step {
            Step::Tabs(workspace) => next.workspace = workspace.clone(),
            Step::Profile(profile, change) => {
                let secret = match change {
                    SecretChange::Keep => self
                        .profiles
                        .get(&profile.id)
                        .and_then(|(_, secret)| secret.clone()),
                    SecretChange::Clear => None,
                    SecretChange::Replace(secret) => Some(secret.clone()),
                };
                next.profiles
                    .insert(profile.id.clone(), ((**profile).clone(), secret));
            }
            Step::Duplicate { source, id } => {
                let mut profile = self.profiles.get(source)?.0.clone();
                profile.id = id.clone();
                profile.name = copy_name(id);
                next.profiles.insert(id.clone(), (profile, None));
            }
            Step::Delete(id) => {
                next.profiles.remove(id);
            }
            Step::Preferences(preferences) => next.preferences = preferences.clone(),
            Step::History(id) => {
                next.history.insert(id.clone());
            }
        }
        Some(next)
    }
}

pub fn possible(states: Vec<Saved>, step: &Step, confirmed: bool) -> Vec<Saved> {
    let mut next: Vec<Saved> = Vec::new();
    let after = states.iter().filter_map(|state| state.after(step));
    let before = states.iter().filter(|_| !confirmed).cloned();
    for state in after.chain(before) {
        if !next.contains(&state) {
            next.push(state);
        }
    }
    next
}

fn copy_name(id: &str) -> String {
    format!("Copy {id}")
}

fn profile(id: &str, random: &mut Random) -> ConnectionProfile {
    ConnectionProfile {
        id: id.into(),
        name: format!("Connection {}", random.below(1000)),
        group_id: None,
        configuration: ProfileConfiguration::Postgres {
            proxy: None,
            host: format!("db{}.example", random.below(1000)),
            port: 5432,
            database: "app".into(),
            user: "ada".into(),
            tls: Default::default(),
            ssh: None,
        },
        credential_ref: None,
        ssh_credential_ref: None,
        ssh_private_key_ref: None,
        tls_credential_ref: None,
        proxy_credential_ref: None,
        ssh_jump_credential_refs: Default::default(),
        ssh_jump_private_key_refs: Default::default(),
        environment: Default::default(),
        environment_label: None,
        color: Default::default(),
        safety: Default::default(),
        row_limit: 0,
    }
}

fn sql(random: &mut Random) -> String {
    let line = format!("SELECT 'é{}' AS value;\n", random.value());
    line.repeat(1 + random.below(600))
}

fn change_tabs(tabs: &mut Vec<WorkspaceTab>, step: usize, random: &mut Random) {
    let choice = random.below(4);
    if tabs.len() > 2 && choice == 0 {
        tabs.remove(random.below(tabs.len()));
    } else if tabs.len() > 1 && choice == 1 {
        let last = tabs.len() - 1;
        tabs.swap(0, last);
    } else if choice == 2 {
        tabs.push(WorkspaceTab::Object(ObjectTab {
            profile_id: "p0".into(),
            object_type: "table".into(),
            object_id: format!("public.table_{step}"),
            label: format!("table_{step}"),
            pane: 0,
        }));
    }
    let edited = tabs.iter_mut().rev().find_map(|tab| match tab {
        WorkspaceTab::Sql(document) => Some(document),
        WorkspaceTab::Object(_) => None,
    });
    match edited {
        Some(document) if choice != 3 => document.sql = sql(random),
        _ => tabs.push(WorkspaceTab::Sql(EditorDocument {
            id: format!("tab-{step}"),
            title: format!("Query {step}"),
            sql: sql(random),
            profile_id: Some("p0".into()),
            file_path: None,
            cursor_offset: 0,
            selection_anchor: 0,
            modified: true,
        })),
    }
}

pub fn plan(seed: u64) -> Vec<Step> {
    let mut random = Random::new(seed);
    let mut tabs = Vec::new();
    let mut steps = vec![Step::Profile(
        Box::new(profile("p0", &mut random)),
        SecretChange::Replace("first secret".into()),
    )];
    for index in 1..STEPS {
        steps.push(match random.below(10) {
            0..5 => {
                change_tabs(&mut tabs, index, &mut random);
                Step::Tabs(WorkspaceSnapshot {
                    active_index: random.below(tabs.len()),
                    tabs: tabs.clone(),
                })
            }
            5 | 6 => {
                let id = format!("p{}", random.below(3));
                let change = match random.below(4) {
                    0 => SecretChange::Keep,
                    1 => SecretChange::Clear,
                    _ => SecretChange::Replace(format!("secret {index}")),
                };
                Step::Profile(Box::new(profile(&id, &mut random)), change)
            }
            7 if random.below(2) == 0 => Step::Delete(format!("p{}", random.below(3))),
            7 => Step::Duplicate {
                source: "p0".into(),
                id: format!("copy{index}"),
            },
            8 => Step::Preferences(QueryPreferences {
                timeout_seconds: random.below(1000) as u32,
                ..Default::default()
            }),
            _ => Step::History(format!("query-{index}")),
        });
    }
    steps
}

pub struct Session {
    engine: Engine,
    credentials: Arc<FileCredentials>,
    stored_sql: HashMap<String, String>,
    token: u64,
}

impl Session {
    pub fn open(folder: &Path) -> std::io::Result<Self> {
        let credentials = Arc::new(FileCredentials::new(folder)?);
        let engine = Engine::new_with_credentials(
            EngineConfig {
                storage_path: Some(folder.join("choscordb.sqlite")),
                ..Default::default()
            },
            Vec::new(),
            credentials.clone(),
        )?;
        Ok(Self {
            engine,
            credentials,
            stored_sql: HashMap::new(),
            token: 0,
        })
    }

    fn answer(&mut self) -> Result<Event, String> {
        let deadline = Instant::now() + EVENT_LIMIT;
        while Instant::now() < deadline {
            match self.engine.try_event() {
                Some(
                    Event::ProfileFailed { error, .. }
                    | Event::RecoveryFailed { error, .. }
                    | Event::HistoryWriteFailed { error, .. },
                ) => return Err(error.message),
                Some(event) => return Ok(event),
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        Err("the engine did not answer".into())
    }

    fn update(&self, workspace: &WorkspaceSnapshot) -> WorkspaceUpdate {
        WorkspaceUpdate {
            tabs: workspace
                .tabs
                .iter()
                .map(|tab| match tab {
                    WorkspaceTab::Sql(document)
                        if self.stored_sql.get(&document.id) == Some(&document.sql) =>
                    {
                        WorkspaceTabUpdate::StoredSql(EditorDocument {
                            sql: String::new(),
                            ..document.clone()
                        })
                    }
                    tab => WorkspaceTabUpdate::Tab(tab.clone()),
                })
                .collect(),
            active_index: workspace.active_index,
        }
    }

    pub fn run(&mut self, step: &Step) -> Result<(), String> {
        self.token += 1;
        let token = self.token;
        match step {
            Step::Tabs(workspace) => self
                .engine
                .workspace_tabs_save(self.update(workspace), token),
            Step::Profile(profile, change) => self.engine.profile_save_with_secret(
                (**profile).clone(),
                match change {
                    SecretChange::Keep => CredentialUpdate::Keep,
                    SecretChange::Clear => CredentialUpdate::Clear,
                    SecretChange::Replace(secret) => {
                        CredentialUpdate::Replace(Secret::new(secret.clone()))
                    }
                },
                token,
            ),
            Step::Duplicate { source, id } => {
                self.engine
                    .profile_duplicate(source.clone(), id.clone(), copy_name(id), token)
            }
            Step::Delete(id) => self.engine.profile_delete(id.clone(), token),
            Step::Preferences(preferences) => self
                .engine
                .query_preferences_set(preferences.clone(), token),
            Step::History(id) => self.engine.history_record(
                HistoryEntry {
                    id: id.clone(),
                    profile_id: None,
                    sql: "SELECT 1".into(),
                    timestamp: i64::from(i32::MAX),
                    duration_ms: 1,
                    status: HistoryStatus::Completed,
                    row_count: Some(1),
                },
                token,
            ),
        }
        .map_err(|error| error.to_string())?;
        let answer = self.answer();
        if let Step::Tabs(workspace) = step {
            self.stored_sql.clear();
            if answer.is_ok() {
                self.stored_sql
                    .extend(workspace.tabs.iter().filter_map(|tab| match tab {
                        WorkspaceTab::Sql(document) => {
                            Some((document.id.clone(), document.sql.clone()))
                        }
                        WorkspaceTab::Object(_) => None,
                    }));
            }
        }
        answer.map(|_| ())
    }

    pub fn saved(&mut self) -> Result<Saved, String> {
        let unexpected = || "the engine sent an unexpected answer".to_owned();
        let submit = |result: Result<(), choscordb_core::SubmitError>| {
            result.map_err(|error| error.to_string())
        };
        submit(self.engine.workspace_tabs_restore(0))?;
        let Event::WorkspaceTabsRestored { snapshot, .. } = self.answer()? else {
            return Err(unexpected());
        };
        submit(self.engine.profile_list(0))?;
        let Event::Profiles { profiles, .. } = self.answer()? else {
            return Err(unexpected());
        };
        submit(self.engine.query_preferences_get(0))?;
        let Event::QueryPreferences { preferences, .. } = self.answer()? else {
            return Err(unexpected());
        };
        submit(self.engine.history_list(1000, 0, 0))?;
        let Event::HistoryListed { entries, .. } = self.answer()? else {
            return Err(unexpected());
        };
        let mut saved = BTreeMap::new();
        for mut profile in profiles {
            let secret = profile
                .credential_ref
                .take()
                .map(|reference| self.credentials.get(&reference))
                .transpose()
                .map_err(|_| format!("the password of {} is lost", profile.id))?
                .map(|secret| secret.expose().to_owned());
            saved.insert(profile.id.clone(), (profile, secret));
        }
        Ok(Saved {
            workspace: snapshot,
            profiles: saved,
            preferences,
            history: entries.into_iter().map(|entry| entry.id).collect(),
        })
    }

    pub fn stored_passwords(&self) -> std::io::Result<usize> {
        Ok(self.credentials.references()?.len())
    }
}
