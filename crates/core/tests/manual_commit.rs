use choscordb_core::*;
use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

struct NoTransactions;

#[async_trait::async_trait]
impl DatabaseDriver for NoTransactions {
    fn id(&self) -> &'static str {
        "sqlite"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            transactions: false,
            ..SqliteDriver.capabilities()
        }
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        SqliteDriver.connect(options).await
    }
}

fn run(engine: &mut Engine, connection: ConnectionId, auto_commit: bool) -> Option<DriverError> {
    let query = engine
        .execute(
            connection,
            "CREATE TABLE IF NOT EXISTS t(a INTEGER)".into(),
            QueryOptions {
                auto_commit,
                ..QueryOptions::default()
            },
        )
        .unwrap();
    engine.fetch_page_at(query, 0).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match engine.try_event() {
            Some(Event::QueryFailed { query: id, error }) if id == query => return Some(error),
            Some(Event::QueryState {
                query: id,
                state: QueryState::Completed { .. },
            }) if id == query => return None,
            _ => {}
        }
        assert!(Instant::now() < deadline, "no query outcome");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_driver_without_transactions_refuses_manual_commit_and_stays_usable() {
    let mut engine = Engine::new(EngineConfig::default(), vec![Arc::new(NoTransactions)]).unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            },
        )
        .unwrap();
    let error = run(&mut engine, connection, false).expect("manual commit was accepted");
    assert_eq!(error.kind, ErrorKind::Unsupported);
    assert!(error.message.contains("no transactions"), "{error}");
    let accepted = run(&mut engine, connection, true);
    assert!(accepted.is_none(), "{accepted:?}");
}
