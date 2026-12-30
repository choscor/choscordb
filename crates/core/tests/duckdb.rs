use choscordb_core::{
    BackupDirection, BackupRequest, ConnectionProfile, Engine, Event, MeasureRequest,
    ProfileConfiguration, SafetyLevel,
};
use choscordb_driver_api::{ErrorKind, PageSize, QueryOptions, Value};
use choscordb_sql_language::SqlDialect;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn engine() -> Engine {
    let library = PathBuf::from(
        std::env::var_os("CHOSCORDB_TEST_DUCKDB_LIBRARY")
            .expect("CHOSCORDB_TEST_DUCKDB_LIBRARY must name the DuckDB engine library"),
    );
    Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_duckdb::DuckDbDriver::new(Some(
            library,
        )))],
    )
    .unwrap()
}

fn profile(path: &Path, safety: SafetyLevel) -> ConnectionProfile {
    ConnectionProfile {
        id: format!("duckdb-{}", path.display()),
        name: "DuckDB".into(),
        group_id: None,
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
        configuration: ProfileConfiguration::Duckdb {
            path: path.to_str().unwrap().into(),
            read_only: false,
        },
        row_limit: 0,
    }
}

fn until(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(event) = engine.try_event()
            && predicate(&event)
        {
            return event;
        }
        assert!(Instant::now() < deadline, "no DuckDB engine event arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn connect(engine: &mut Engine, path: &Path, safety: SafetyLevel) -> choscordb_driver_api::Handle {
    let connection = engine.connect_profile(profile(path, safety), None).unwrap();
    let event = until(engine, |event| {
        matches!(
            event,
            Event::Connected { .. } | Event::ConnectionFailed { .. }
        )
    });
    assert!(matches!(event, Event::Connected { .. }), "{event:?}");
    connection
}

fn run(
    engine: &mut Engine,
    connection: choscordb_driver_api::Handle,
    sql: &str,
) -> Result<Vec<Vec<Value>>, ErrorKind> {
    let query = engine
        .execute(
            connection,
            sql.into(),
            QueryOptions {
                page_size: PageSize::new(100).unwrap(),
                ..QueryOptions::default()
            },
        )
        .unwrap();
    match until(engine, |event| {
        matches!(event, Event::Schema { .. } | Event::QueryFailed { .. })
    }) {
        Event::QueryFailed { error, .. } => return Err(error.kind),
        _ => engine.fetch_page(query).unwrap(),
    }
    match until(engine, |event| {
        matches!(event, Event::Page { .. } | Event::QueryFailed { .. })
    }) {
        Event::Page { page, .. } => Ok(page.rows.clone()),
        Event::QueryFailed { error, .. } => Err(error.kind),
        _ => unreachable!(),
    }
}

fn disconnect(engine: &mut Engine, connection: choscordb_driver_api::Handle) {
    engine.disconnect(connection).unwrap();
    until(engine, |event| matches!(event, Event::Disconnected { .. }));
}

#[test]
#[ignore = "requires the DuckDB engine"]
fn a_measured_plan_times_each_step() {
    let folder = tempfile::tempdir().unwrap();
    let mut engine = engine();
    let connection = connect(
        &mut engine,
        &folder.path().join("sales.duckdb"),
        SafetyLevel::default(),
    );
    let request = MeasureRequest {
        statement: "SELECT i % 7, count(*) FROM range(200000) AS t(i) GROUP BY 1",
        dialect: SqlDialect::Duckdb,
        safety: SafetyLevel::Silent,
    };
    engine
        .measure_plan(connection, &request, false, None, 9)
        .unwrap();
    let event = until(&mut engine, |event| {
        matches!(
            event,
            Event::ExplainReady { .. } | Event::ExplainFailed { .. }
        )
    });
    let Event::ExplainReady { plan, .. } = event else {
        panic!("{event:?}")
    };
    assert!(
        plan.nodes.iter().all(|node| node.timing.is_some()),
        "{plan:?}"
    );
    assert!(plan.summary.contains(" Slowest: "), "{plan:?}");
    disconnect(&mut engine, connection);
}

#[test]
#[ignore = "requires the DuckDB engine"]
fn a_profile_runs_queries_and_a_read_only_safety_level_opens_the_file_read_only() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sales.duckdb");
    let mut engine = engine();
    let connection = connect(&mut engine, &path, SafetyLevel::default());
    run(&mut engine, connection, "CREATE TABLE t AS SELECT 7 AS a").unwrap();
    assert_eq!(
        run(&mut engine, connection, "FROM t"),
        Ok(vec![vec![Value::Integer(7)]])
    );
    disconnect(&mut engine, connection);
    let connection = connect(&mut engine, &path, SafetyLevel::ReadOnly);
    assert_eq!(
        run(&mut engine, connection, "SELECT a FROM t"),
        Ok(vec![vec![Value::Integer(7)]])
    );
    assert!(run(&mut engine, connection, "INSERT INTO t VALUES (8)").is_err());
    disconnect(&mut engine, connection);
}

#[test]
#[ignore = "requires the DuckDB engine"]
fn a_backup_copies_the_database_into_a_new_file_only() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("it's.duckdb");
    let backup = folder.path().join("it's a copy.duckdb");
    let mut engine = engine();
    let connection = connect(&mut engine, &path, SafetyLevel::default());
    run(&mut engine, connection, "CREATE TABLE t AS SELECT 7 AS a").unwrap();
    let start = |engine: &mut Engine| {
        let request =
            BackupRequest::new(BackupDirection::Backup, backup.to_str().unwrap(), "", &[]).unwrap();
        engine.start_backup(connection, request).unwrap();
        until(engine, |event| {
            matches!(
                event,
                Event::BackupFinished { .. } | Event::BackupFailed { .. }
            )
        })
    };
    let event = start(&mut engine);
    assert!(matches!(event, Event::BackupFinished { .. }), "{event:?}");
    let event = start(&mut engine);
    assert!(
        matches!(&event, Event::BackupFailed { error, .. }
            if error.message == "Choose a new file. DuckDB cannot back up into an existing file."),
        "{event:?}"
    );
    disconnect(&mut engine, connection);
    let copy = connect(&mut engine, &backup, SafetyLevel::default());
    assert_eq!(
        run(&mut engine, copy, "SELECT a FROM t"),
        Ok(vec![vec![Value::Integer(7)]])
    );
    disconnect(&mut engine, copy);
}
