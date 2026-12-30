#[path = "assistant_client.rs"]
mod assistant_client;

use assistant_client::Assistant;
use choscordb_core::{
    ASSISTANT_ENDPOINT_FILE, AssistantAccess, AssistantNotice, AssistantPreferences,
    ConnectionProfile, CredentialUpdate, Engine, EngineConfig, Event, ProfileConfiguration,
    SafetyLevel,
};
use choscordb_credentials::{CredentialStore, Secret as Saved};
use choscordb_driver_api::{ConnectionId, DatabaseDriver, QueryOptions, Secret};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);

struct Password(String);

impl CredentialStore for Password {
    fn get(&self, _: &str) -> choscordb_credentials::Result<Saved> {
        Ok(Saved::new(self.0.clone()))
    }
    fn put(&self, _: &str, _: &Saved) -> choscordb_credentials::Result<()> {
        Ok(())
    }
    fn delete(&self, _: &str) -> choscordb_credentials::Result<()> {
        Ok(())
    }
}

pub struct Server {
    folder: tempfile::TempDir,
    engine: Engine,
    configuration: ProfileConfiguration,
    password: String,
    owner: ConnectionId,
    state: &'static str,
}

impl Server {
    pub fn new(
        driver: Arc<dyn DatabaseDriver>,
        configuration: ProfileConfiguration,
        password: &Secret,
        state: &'static str,
    ) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new_with_credentials(
            EngineConfig {
                storage_path: Some(folder.path().join("choscordb.sqlite")),
                ..Default::default()
            },
            vec![driver],
            Arc::new(Password(password.expose().to_owned())),
        )
        .unwrap();
        let mut server = Self {
            folder,
            engine,
            configuration,
            password: password.expose().to_owned(),
            owner: ConnectionId {
                slot: 0,
                generation: 0,
            },
            state,
        };
        server.owner = server.connect(SafetyLevel::Silent);
        server
    }

    fn profile(&self, safety: SafetyLevel) -> ConnectionProfile {
        ConnectionProfile {
            id: "shop".into(),
            name: "Shop".into(),
            group_id: None,
            configuration: self.configuration.clone(),
            credential_ref: Some("shop".into()),
            proxy_credential_ref: None,
            ssh_jump_credential_refs: Default::default(),
            ssh_jump_private_key_refs: Default::default(),
            environment: Default::default(),
            environment_label: None,
            color: Default::default(),
            safety,
            tls_credential_ref: None,
            ssh_credential_ref: None,
            ssh_private_key_ref: None,
            row_limit: 0,
            assistant: AssistantAccess::ReadOnly,
        }
    }

    fn until<T>(&mut self, mut seen: impl FnMut(&Event) -> Option<T>) -> T {
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Some(found) = self.engine.try_event().as_ref().and_then(&mut seen) {
                return found;
            }
            assert!(Instant::now() < deadline, "the event did not arrive");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn connect(&mut self, safety: SafetyLevel) -> ConnectionId {
        let profile = self.profile(safety);
        let connection = self.engine.connect_profile(profile, None).unwrap();
        self.until(|event| match event {
            Event::Connected { connection: id, .. } if *id == connection => Some(()),
            Event::ConnectionFailed { error, .. } => panic!("{error}"),
            _ => None,
        });
        connection
    }

    fn run(&mut self, connection: ConnectionId, sql: &str) -> Result<String, String> {
        let query = self
            .engine
            .execute(connection, sql.into(), QueryOptions::default())
            .unwrap();
        let ran = self.until(|event| match event {
            Event::Schema { .. } => Some(Ok(())),
            Event::QueryFailed { error, .. } => Some(Err(error.message.clone())),
            _ => None,
        });
        ran?;
        self.engine.fetch_page_at(query, 0).unwrap();
        let rows = self.until(|event| match event {
            Event::StoredPage { page, .. } => Some(Ok(format!("{:?}", page.rows))),
            Event::QueryFailed { error, .. } => Some(Err(error.message.clone())),
            _ => None,
        });
        self.engine.release_query(query).unwrap();
        rows
    }

    pub fn prepare(&mut self, statements: &[&str]) {
        for sql in statements {
            if let Err(error) = self.run(self.owner, sql) {
                assert!(sql.starts_with("DROP"), "{sql}: {error}");
            }
        }
    }

    fn state(&mut self) -> String {
        self.run(self.owner, self.state).unwrap()
    }

    fn share(&mut self) -> Assistant {
        self.engine
            .profile_save_with_secret(
                self.profile(SafetyLevel::Silent),
                CredentialUpdate::Replace(Saved::new(self.password.clone())),
                1,
            )
            .unwrap();
        self.until(|event| match event {
            Event::ProfileSaved { .. } => Some(()),
            Event::ProfileFailed { error, .. } => panic!("{error}"),
            _ => None,
        });
        self.engine
            .assistant_preferences_set(AssistantPreferences { enabled: true }, 2)
            .unwrap();
        self.until(|event| {
            matches!(event, Event::Assistant(AssistantNotice::Preferences { .. })).then_some(())
        });
        let file = self.folder.path().join(ASSISTANT_ENDPOINT_FILE);
        let deadline = Instant::now() + LIMIT;
        while !file.exists() {
            assert!(Instant::now() < deadline, "the app did not start listening");
            std::thread::sleep(Duration::from_millis(1));
        }
        Assistant::new(&file)
    }

    pub fn assistant_reads(&mut self, statements: &[&str]) {
        let mut assistant = self.share();
        for sql in statements {
            if let Err(error) = assistant.run("run_query", sql) {
                panic!("{sql}: {error}");
            }
        }
    }

    pub fn assistant_cannot_run(&mut self, statements: &[&str]) {
        let before = self.state();
        let mut assistant = self.share();
        for sql in statements {
            for tool in ["run_query", "run_change"] {
                let answer = assistant.call(tool, json!({"connection": "shop", "sql": sql}));
                let refusal = answer.expect_err(sql);
                assert!(!refusal.contains("could not open"), "{sql}: {refusal}");
            }
            assert_eq!(self.state(), before, "{sql}");
        }
    }

    pub fn read_only_session_blocks(&mut self, statements: &[&str]) {
        let before = self.state();
        let locked = self.connect(SafetyLevel::ReadOnly);
        for sql in statements {
            let answer = self.run(locked, sql);
            assert!(answer.is_err(), "{sql}: {answer:?}");
            assert_eq!(self.state(), before, "{sql}");
        }
        self.engine.disconnect(locked).unwrap();
    }
}
