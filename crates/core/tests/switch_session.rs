use async_trait::async_trait;
use choscordb_core::{
    ConnectionProfile, Engine, EngineConfig, Event, PostgresTls, ProfileConfiguration,
    ProfileSecrets, QueryState, SubmitError,
};
use choscordb_driver_api::*;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Sessions = Arc<Mutex<Vec<(String, Option<String>)>>>;

struct Driver(Sessions);
struct Session;
struct Unheard;

#[async_trait]
impl CancelHandle for Unheard {
    async fn cancel(&self) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl DatabaseDriver for Driver {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        let ConnectionOptions::Postgres {
            database, password, ..
        } = options
        else {
            return Err(DriverError::new(ErrorKind::InvalidInput, "options"));
        };
        let password = password.map(|secret| secret.expose().to_owned());
        self.0.lock().unwrap().push((database, password));
        Ok(Box::new(Session))
    }
}

#[async_trait]
impl Connection for Session {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Unheard)
    }
    async fn execute_bounded(
        &mut self,
        _: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        std::future::pending().await
    }
    async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        Ok(Vec::new())
    }
    async fn commit(&mut self) -> Result<()> {
        Ok(())
    }
    async fn rollback(&mut self) -> Result<()> {
        Ok(())
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

fn profile(database: &str) -> ConnectionProfile {
    ConnectionProfile {
        id: "shop".into(),
        name: "Shop".into(),
        group_id: None,
        configuration: ProfileConfiguration::Postgres {
            proxy: None,
            ssh: None,
            host: "localhost".into(),
            port: 5432,
            database: database.into(),
            user: "app".into(),
            tls: PostgresTls::default(),
        },
        credential_ref: None,
        proxy_credential_ref: None,
        ssh_jump_credential_refs: Default::default(),
        ssh_jump_private_key_refs: Default::default(),
        environment: Default::default(),
        environment_label: None,
        color: Default::default(),
        safety: Default::default(),
        tls_credential_ref: None,
        ssh_credential_ref: None,
        ssh_private_key_ref: None,
        row_limit: 0,
        assistant: Default::default(),
    }
}

fn typed(password: &str) -> ProfileSecrets {
    ProfileSecrets {
        database: Some(Secret::new(password)),
        ..Default::default()
    }
}

fn wait<T>(engine: &mut Engine, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(found) = engine.try_event().and_then(&mut pick) {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for an event");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn connected(sessions: &Sessions) -> (Engine, ConnectionId) {
    let config = EngineConfig {
        cancellation_grace: Duration::from_millis(50),
        ..Default::default()
    };
    let mut engine = Engine::new(config, vec![Arc::new(Driver(sessions.clone()))]).unwrap();
    let connection = engine
        .connect_profile_with_secrets(profile("shop"), typed("only-typed"))
        .unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. }).then_some(())
    });
    (engine, connection)
}

fn switched(engine: &mut Engine, token: u64) {
    wait(engine, |event| match event {
        Event::DatabaseSwitched { request_token, .. } if request_token == token => Some(()),
        Event::DatabaseSwitchFailed { error, .. } => panic!("{}", error.message),
        _ => None,
    });
}

#[test]
fn a_switch_uses_the_password_that_was_typed_but_not_saved() {
    let sessions = Sessions::default();
    let (mut engine, connection) = connected(&sessions);
    for (token, database) in [(1, "copy"), (2, "shop")] {
        engine
            .switch_profile_database(connection, profile(database), Default::default(), token)
            .unwrap();
        switched(&mut engine, token);
    }
    let password = || Some("only-typed".to_owned());
    assert_eq!(
        *sessions.lock().unwrap(),
        [
            ("shop".to_owned(), password()),
            ("copy".to_owned(), password()),
            ("shop".to_owned(), password()),
        ]
    );
}

#[test]
fn a_change_is_refused_until_the_switch_is_reported() {
    let sessions = Sessions::default();
    let (mut engine, connection) = connected(&sessions);
    let edit = || EditBatch {
        statements: vec![EditStatement {
            sql: "UPDATE orders SET total = 1".into(),
            params: Vec::new(),
            expected_rows: None,
        }],
    };
    engine
        .switch_profile_database(connection, profile("copy"), Default::default(), 3)
        .unwrap();
    assert_eq!(
        engine.apply_edit_batch(connection, edit(), None, 4),
        Err(SubmitError::DatabaseSwitching)
    );
    assert_eq!(
        engine.apply_ddl(connection, vec!["DROP TABLE orders".into()], 5),
        Err(SubmitError::DatabaseSwitching)
    );
    assert_eq!(
        engine.switch_profile_database(connection, profile("shop"), Default::default(), 6),
        Err(SubmitError::DatabaseSwitching)
    );
    switched(&mut engine, 3);
    assert_eq!(engine.apply_edit_batch(connection, edit(), None, 7), Ok(()));
}

#[test]
fn a_query_that_does_not_stop_says_why_the_connection_closed() {
    let sessions = Sessions::default();
    let (mut engine, connection) = connected(&sessions);
    let query = engine
        .execute(connection, "SELECT sleep()".into(), Default::default())
        .unwrap();
    wait(&mut engine, |event| match event {
        Event::QueryState {
            state: QueryState::Running,
            ..
        } => Some(()),
        _ => None,
    });
    engine.cancel(query).unwrap();
    let error = wait(&mut engine, |event| match event {
        Event::QueryFailed { error, .. } => Some(error),
        _ => None,
    });
    assert_eq!(error.kind, ErrorKind::Disconnected);
    assert_eq!(
        error.message,
        "The database did not stop the query in time, so the connection closed."
    );
    wait(&mut engine, |event| {
        matches!(event, Event::Disconnected { .. }).then_some(())
    });
}
