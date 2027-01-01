use choscordb_core::{Engine, EngineConfig, Event, HistoryStatus};
use choscordb_driver_api::{
    Connection, ConnectionId, ConnectionOptions, DatabaseDriver, DriverCapabilities, PageSize,
    QueryId, QueryOptions,
};
use choscordb_driver_sqlite::SqliteDriver;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
type Stop = fn(&mut Engine, ConnectionId, QueryId);
fn paged() -> QueryOptions {
    QueryOptions {
        page_size: PageSize::new(100).unwrap(),
        ..QueryOptions::default()
    }
}
fn until(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = engine.try_event()
            && predicate(&event)
        {
            return event;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn execution_records_original_rows_profile_and_failure() {
    let mut engine = Engine::new(
        EngineConfig::default(),
        vec![Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            },
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    let query = engine
        .execute_with_profile(
            connection,
            "SELECT 1 UNION ALL SELECT 2".into(),
            paged(),
            Some("profile".into()),
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Schema { .. }));
    engine.fetch_page(query).unwrap();
    until(&mut engine, |e| matches!(e, Event::QueryFinished { .. }));
    engine.fetch_page_at(query, 0).unwrap();
    until(&mut engine, |e| matches!(e, Event::StoredPage { .. }));
    engine.history_list(10, 0, 1).unwrap();
    let Event::HistoryListed { entries, .. } =
        until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
    else {
        unreachable!()
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].profile_id.as_deref(), Some("profile"));
    assert_eq!(entries[0].row_count, Some(2));
    assert_eq!(entries[0].status, HistoryStatus::Completed);
    engine
        .execute(connection, "SELECT missing_column".into(), paged())
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::QueryFailed { .. }));
    engine.history_list(10, 0, 2).unwrap();
    let Event::HistoryListed { entries, .. } =
        until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
    else {
        unreachable!()
    };
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .any(|e| e.status == HistoryStatus::Failed && e.sql == "SELECT missing_column")
    );
}
#[test]
fn cancellation_records_without_consuming_ui_events_and_disconnect_flushes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.sqlite");
    let mut engine = Engine::new(
        EngineConfig {
            storage_path: Some(path.clone()),
            ..Default::default()
        },
        vec![Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            },
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    let query = engine
        .execute(connection, "SELECT 42".into(), QueryOptions::default())
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Schema { .. }));
    engine.cancel(query).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let storage = choscordb_storage::Storage::open(&path).unwrap();
        let entries = storage.history(10, 0).unwrap();
        if !entries.is_empty() {
            assert_eq!(entries[0].status, HistoryStatus::Cancelled);
            assert_eq!(entries[0].row_count, None);
            break;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(2));
    }
    let query = engine
        .execute(connection, "SELECT 99".into(), QueryOptions::default())
        .unwrap();
    until(
        &mut engine,
        |e| matches!(e,Event::Schema{query:q,..} if *q==query),
    );
    engine.disconnect(connection).unwrap();
    until(&mut engine, |e| matches!(e, Event::Disconnected { .. }));
    engine.history_flush(7).unwrap();
    until(&mut engine, |e| {
        matches!(e, Event::HistoryFlushed { request_token: 7 })
    });
    drop(engine);
    let entries = choscordb_storage::Storage::open(path)
        .unwrap()
        .history(10, 0)
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .any(|e| e.sql == "SELECT 99" && e.status == HistoryStatus::Disconnected)
    );
}
#[test]
fn partial_release_records_unknown_count_and_disabled_policy_prevents_new_records() {
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            },
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    let query = engine
        .execute(connection, "SELECT 1".into(), QueryOptions::default())
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Schema { .. }));
    engine.release_query(query).unwrap();
    until(&mut engine, |e| matches!(e, Event::QueryFailed { .. }));
    engine.history_list(10, 0, 1).unwrap();
    let Event::HistoryListed { entries, .. } =
        until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
    else {
        unreachable!()
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].row_count, None);
    assert_eq!(entries[0].status, HistoryStatus::Completed);
    engine.history_clear(2).unwrap();
    until(&mut engine, |e| matches!(e, Event::HistoryCleared { .. }));
    engine
        .history_policy_set(
            choscordb_core::HistoryPolicy {
                enabled: false,
                ..Default::default()
            },
            3,
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::HistoryPolicy { .. }));
    engine
        .execute(connection, "SELECT invalid".into(), QueryOptions::default())
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::QueryFailed { .. }));
    engine.history_list(10, 0, 4).unwrap();
    assert!(
        matches!(until(&mut engine,|e|matches!(e,Event::HistoryListed{..})),Event::HistoryListed{entries,..} if entries.is_empty())
    );
}
#[test]
fn history_storage_failure_is_redacted_and_does_not_fail_successful_query() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::new(
        EngineConfig {
            storage_path: Some(dir.path().into()),
            ..Default::default()
        },
        vec![Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            },
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    let query = engine
        .execute(connection, "SELECT 'private-history-text'".into(), paged())
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Schema { .. }));
    engine.fetch_page(query).unwrap();
    let mut finished = false;
    let mut failed_history = false;
    let end = Instant::now() + Duration::from_secs(5);
    while !finished || !failed_history {
        if let Some(event) = engine.try_event() {
            match event {
                Event::QueryFinished { .. } => finished = true,
                Event::HistoryWriteFailed {
                    query: recorded,
                    error,
                } => {
                    assert_eq!(recorded, query);
                    assert!(!error.message.contains("private-history-text"));
                    failed_history = true;
                }
                Event::QueryFailed { .. } => panic!("history must not fail execution"),
                _ => {}
            }
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
}
struct HeldDriver(Arc<tokio::sync::Semaphore>);
#[async_trait::async_trait]
impl DatabaseDriver for HeldDriver {
    fn id(&self) -> &'static str {
        SqliteDriver.id()
    }
    fn capabilities(&self) -> DriverCapabilities {
        SqliteDriver.capabilities()
    }
    async fn connect(
        &self,
        options: ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn Connection>> {
        self.0.acquire().await.unwrap().forget();
        SqliteDriver.connect(options).await
    }
}
#[test]
fn queued_history_is_final_before_the_connection_failure_event() {
    let connect = Arc::new(tokio::sync::Semaphore::new(0));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.sqlite");
    let mut engine = Engine::new(
        EngineConfig {
            storage_path: Some(path.clone()),
            ..Default::default()
        },
        vec![Arc::new(HeldDriver(connect.clone()))],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: dir.path().join("missing/db.sqlite"),
                read_only: true,
            },
        )
        .unwrap();
    engine
        .execute(connection, "SELECT 7".into(), QueryOptions::default())
        .unwrap();
    connect.add_permits(1);
    until(&mut engine, |e| matches!(e, Event::ConnectionFailed { .. }));
    engine.history_flush(9).unwrap();
    until(&mut engine, |e| {
        matches!(e, Event::HistoryFlushed { request_token: 9 })
    });
    let entries = choscordb_storage::Storage::open(&path)
        .unwrap()
        .history(10, 0)
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].sql, "SELECT 7");
    assert_eq!(entries[0].status, HistoryStatus::Disconnected);
}
#[test]
fn applied_grid_edits_record_their_history_text_and_outcome() {
    use choscordb_core::EditHistory;
    use choscordb_driver_api::{EditBatch, EditStatement, Value};
    let mut engine = Engine::new(
        EngineConfig::default(),
        vec![Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            ConnectionOptions::Sqlite {
                path: ":memory:".into(),
                read_only: false,
            },
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    let batch = |sql: &str| EditBatch {
        statements: vec![EditStatement {
            sql: sql.into(),
            params: vec![Value::Text("old".into())],
            expected_rows: None,
        }],
    };
    let history = |sql: &str| EditHistory {
        sql: format!("-- Original rows before the change:\n-- v = text \"old\"\n\n{sql}"),
        profile_id: Some("profile".into()),
    };
    engine
        .apply_edit_batch(
            connection,
            EditBatch {
                statements: vec![EditStatement {
                    sql: "CREATE TABLE t(v TEXT)".into(),
                    params: vec![],
                    expected_rows: None,
                }],
            },
            None,
            1,
        )
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::EditApplied { .. }));
    let insert = "INSERT INTO t(v) VALUES (?)";
    engine
        .apply_edit_batch(connection, batch(insert), Some(history(insert)), 2)
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::EditApplied { .. }));
    let missing = "INSERT INTO missing(v) VALUES (?)";
    engine
        .apply_edit_batch(connection, batch(missing), Some(history(missing)), 3)
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::EditFailed { .. }));
    engine.history_flush(4).unwrap();
    until(&mut engine, |e| matches!(e, Event::HistoryFlushed { .. }));
    engine.history_list(10, 0, 5).unwrap();
    let Event::HistoryListed { entries, .. } =
        until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
    else {
        unreachable!()
    };
    assert_eq!(entries.len(), 2);
    let applied = entries
        .iter()
        .find(|e| e.sql == history(insert).sql)
        .unwrap();
    assert_eq!(applied.status, HistoryStatus::Completed);
    assert_eq!(applied.row_count, Some(1));
    assert_eq!(applied.profile_id.as_deref(), Some("profile"));
    let failed = entries
        .iter()
        .find(|e| e.sql == history(missing).sql)
        .unwrap();
    assert_eq!(failed.status, HistoryStatus::Failed);
}

#[test]
fn a_query_that_showed_rows_stays_completed_when_the_connection_closes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.sqlite");
    let mut engine = Engine::new(
        EngineConfig {
            storage_path: Some(path),
            ..Default::default()
        },
        vec![Arc::new(SqliteDriver)],
    )
    .unwrap();
    let options = ConnectionOptions::Sqlite {
        path: ":memory:".into(),
        read_only: false,
    };
    let connection = engine.connect("sqlite", options).unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    let sql =
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n LIMIT 1000) SELECT i FROM n";
    let query = engine.execute(connection, sql.into(), paged()).unwrap();
    until(&mut engine, |e| matches!(e, Event::Schema { .. }));
    engine.fetch_page(query).unwrap();
    until(&mut engine, |e| matches!(e, Event::Page { .. }));
    engine.disconnect(connection).unwrap();
    until(&mut engine, |e| matches!(e, Event::Disconnected { .. }));
    engine.history_flush(4).unwrap();
    until(&mut engine, |e| matches!(e, Event::HistoryFlushed { .. }));
    engine.history_list(10, 0, 5).unwrap();
    let Event::HistoryListed { entries, .. } =
        until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
    else {
        unreachable!()
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].status, HistoryStatus::Completed);
}

#[test]
fn a_write_that_showed_rows_is_never_completed_when_it_stops_early() {
    let connection_closes = |engine: &mut Engine, connection, _| {
        engine.disconnect(connection).unwrap();
        until(engine, |e| matches!(e, Event::Disconnected { .. }));
    };
    let result_closes = |engine: &mut Engine, _, query| {
        engine.release_query(query).unwrap();
        until(engine, |e| matches!(e, Event::QueryFailed { .. }));
    };
    let stops: [(Stop, HistoryStatus); 2] = [
        (connection_closes, HistoryStatus::Disconnected),
        (result_closes, HistoryStatus::Cancelled),
    ];
    for (stop, expected) in stops {
        let mut engine = Engine::new(Default::default(), vec![Arc::new(SqliteDriver)]).unwrap();
        let options = ConnectionOptions::Sqlite {
            path: ":memory:".into(),
            read_only: false,
        };
        let connection = engine.connect("sqlite", options).unwrap();
        until(&mut engine, |e| matches!(e, Event::Connected { .. }));
        engine
            .execute(connection, "CREATE TABLE t(i)".into(), paged())
            .unwrap();
        until(&mut engine, |e| matches!(e, Event::Schema { .. }));
        let sql = "INSERT INTO t WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n LIMIT 1000) SELECT i FROM n RETURNING i";
        let query = engine.execute(connection, sql.into(), paged()).unwrap();
        until(
            &mut engine,
            |e| matches!(e, Event::Schema { query: id, .. } if *id == query),
        );
        engine.fetch_page(query).unwrap();
        until(&mut engine, |e| matches!(e, Event::Page { .. }));
        stop(&mut engine, connection, query);
        engine.history_list(10, 0, 5).unwrap();
        let Event::HistoryListed { entries, .. } =
            until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
        else {
            unreachable!()
        };
        let write = entries.iter().find(|e| e.sql == sql).unwrap();
        assert_eq!(write.status, expected);
    }
}
