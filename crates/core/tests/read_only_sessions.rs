use choscordb_core::*;
use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn profile(safety: SafetyLevel) -> ConnectionProfile {
    ConnectionProfile {
        id: "local".into(),
        name: "Local".into(),
        group_id: None,
        configuration: ProfileConfiguration::Sqlite {
            path: ":memory:".into(),
            read_only: false,
        },
        credential_ref: None,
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
        assistant: Default::default(),
    }
}

fn outcome(engine: &mut Engine) -> std::result::Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match engine.try_event() {
            Some(Event::QueryFailed { error, .. }) => return Err(error.message),
            Some(Event::ConnectionFailed { error, .. }) => return Err(error.message),
            Some(Event::QueryState {
                state: QueryState::Completed { .. },
                ..
            }) => return Ok(()),
            _ => {}
        }
        assert!(Instant::now() < deadline, "no query outcome");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn create_table(safety: SafetyLevel) -> std::result::Result<(), String> {
    let mut engine = Engine::new(EngineConfig::default(), vec![Arc::new(SqliteDriver)]).unwrap();
    let connection = engine.connect_profile(profile(safety), None).unwrap();
    let query = engine
        .execute(
            connection,
            "CREATE TABLE t(a INTEGER)".into(),
            QueryOptions::default(),
        )
        .unwrap();
    engine.fetch_page_at(query, 0).unwrap();
    outcome(&mut engine)
}

#[test]
fn read_only_profiles_lock_the_database_session() {
    let error = create_table(SafetyLevel::ReadOnly).expect_err("write ran on a read-only session");
    assert!(error.contains("readonly"), "{error}");
    assert_eq!(create_table(SafetyLevel::ConfirmWrites), Ok(()));
}

struct WritableOnly;
struct WritableSession(Box<dyn Connection>);

#[async_trait::async_trait]
impl DatabaseDriver for WritableOnly {
    fn id(&self) -> &'static str {
        "sqlite"
    }
    fn capabilities(&self) -> DriverCapabilities {
        SqliteDriver.capabilities()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        let session = SqliteDriver.connect(options).await?;
        Ok(Box::new(WritableSession(session)))
    }
}

#[async_trait::async_trait]
impl Connection for WritableSession {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        self.0.cancellation_handle()
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        options: QueryOptions,
        max: usize,
    ) -> choscordb_driver_api::Result<Box<dyn ResultCursor>> {
        self.0.execute_bounded(sql, options, max).await
    }
    async fn load_metadata(
        &mut self,
        parent: Option<ObjectId>,
    ) -> choscordb_driver_api::Result<Vec<SchemaObject>> {
        self.0.load_metadata(parent).await
    }
    async fn commit(&mut self) -> choscordb_driver_api::Result<()> {
        self.0.commit().await
    }
    async fn rollback(&mut self) -> choscordb_driver_api::Result<()> {
        self.0.rollback().await
    }
    async fn close(&mut self) -> choscordb_driver_api::Result<()> {
        self.0.close().await
    }
}

#[test]
fn test_and_connect_both_refuse_a_server_without_read_only_sessions() {
    let mut engine = Engine::new(EngineConfig::default(), vec![Arc::new(WritableOnly)]).unwrap();
    let next = |engine: &mut Engine| {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(event) = engine.try_event() {
                return event;
            }
            assert!(Instant::now() < deadline, "no connection outcome");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    engine
        .test_profile(profile(SafetyLevel::ReadOnly), None, 1)
        .unwrap();
    assert!(
        matches!(next(&mut engine), Event::ProfileFailed { error, .. } if error.kind == ErrorKind::Unsupported)
    );
    engine
        .connect_profile(profile(SafetyLevel::ReadOnly), None)
        .unwrap();
    assert!(
        matches!(next(&mut engine), Event::ConnectionFailed { error, .. } if error.kind == ErrorKind::Unsupported)
    );
    engine
        .test_profile(profile(SafetyLevel::ConfirmWrites), None, 2)
        .unwrap();
    assert!(matches!(next(&mut engine), Event::ProfileTested { .. }));
}
