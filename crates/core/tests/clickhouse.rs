mod measured_plan;

use choscordb_core::{
    ConnectionProfile, CsvReadOptions, Engine, Event, ImportEncoding, ImportFile, ImportFileFormat,
    ImportMapping, PostgresTls, ProfileConfiguration, SqlFileMode, SqlFileRun, TableImportRequest,
    TableImportTarget,
};
use choscordb_driver_api::{
    GridEditDriver, ImportConflict, PageSize, QueryOptions, SearchScope, Secret, TlsMode,
};
use choscordb_sql_language::SqlDialect;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[path = "support/search.rs"]
mod search;
#[path = "support/search_columns.rs"]
mod search_columns;
use choscordb_core::SearchMode::{Contains, Exact};
use search_columns::{Case, check, statement};

struct Fixture {
    configuration: ProfileConfiguration,
    password: Secret,
}

fn fixture() -> Fixture {
    let value = std::env::var("CHOSCORDB_TEST_CLICKHOUSE").expect(
        "CHOSCORDB_TEST_CLICKHOUSE must name a disposable fixture as user/password@host:port/database",
    );
    let (credentials, address) = value.split_once('@').expect("user/password@address");
    let (user, password) = credentials.split_once('/').expect("user/password");
    let (endpoint, database) = address.split_once('/').expect("host:port/database");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    Fixture {
        configuration: ProfileConfiguration::ClickHouse {
            proxy: None,
            ssh: None,
            host: host.into(),
            port: port.parse().expect("fixture port"),
            database: database.into(),
            user: user.into(),
            tls: PostgresTls {
                mode: TlsMode::Prefer,
                ..Default::default()
            },
        },
        password: Secret::new(password),
    }
}

fn profile(configuration: ProfileConfiguration) -> ConnectionProfile {
    ConnectionProfile {
        id: "clickhouse-fixture".into(),
        name: "ClickHouse fixture".into(),
        group_id: None,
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
        configuration,
        row_limit: 0,
        assistant: Default::default(),
    }
}

fn until(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(event) = engine.try_event() {
            if predicate(&event) {
                return event;
            }
            if let Event::ConnectionFailed { error, .. } | Event::QueryFailed { error, .. } = &event
            {
                panic!("ClickHouse fixture operation failed: {error}")
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for ClickHouse engine event"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn clickhouse_profile_connects_and_streams_rows_through_engine() {
    let fixture = fixture();
    assert_eq!(fixture.configuration.driver_id(), "clickhouse");
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_clickhouse::ClickHouseDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(profile(fixture.configuration), Some(fixture.password))
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    let query = engine
        .execute(
            connection,
            "SELECT arrayJoin(['hello', 'goodbye']) AS greeting ORDER BY greeting DESC".into(),
            QueryOptions {
                page_size: PageSize::new(100).unwrap(),
                ..QueryOptions::default()
            },
        )
        .unwrap();
    let Event::Schema { columns, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Schema { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(
        columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["greeting"]
    );
    engine.fetch_page(query).unwrap();
    let Event::Page { page, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Page { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(
        page.rows,
        vec![
            vec![choscordb_driver_api::Value::Text("hello".into())],
            vec![choscordb_driver_api::Value::Text("goodbye".into())],
        ]
    );
    assert!(!page.has_more);
    engine.disconnect(connection).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Disconnected { connection: id } if *id == connection)
            || matches!(event, Event::QueryFailed { query: id, error }
                if *id == query && error.kind == choscordb_driver_api::ErrorKind::Disconnected)
    });
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn clickhouse_profile_with_an_unknown_database_fails_with_a_typed_error() {
    let fixture = fixture();
    let ProfileConfiguration::ClickHouse {
        proxy,
        ssh,
        host,
        port,
        user,
        tls,
        ..
    } = fixture.configuration
    else {
        unreachable!()
    };
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_clickhouse::ClickHouseDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(
            profile(ProfileConfiguration::ClickHouse {
                proxy,
                ssh,
                host,
                port,
                database: "choscordb_no_such_database".into(),
                user,
                tls,
            }),
            Some(fixture.password),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match engine.try_event() {
            Some(Event::ConnectionFailed { error, .. }) => {
                assert!(!error.message.is_empty());
                break;
            }
            Some(Event::Connected { connection: id, .. }) if id == connection => {
                panic!("an unknown database must not connect")
            }
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the failure"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn connected(safety: choscordb_core::SafetyLevel) -> (Engine, choscordb_driver_api::ConnectionId) {
    let fixture = fixture();
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_clickhouse::ClickHouseDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(
            ConnectionProfile {
                safety,
                ..profile(fixture.configuration)
            },
            Some(fixture.password),
        )
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    (engine, connection)
}

fn failure(
    engine: &mut Engine,
    connection: choscordb_driver_api::ConnectionId,
    sql: &str,
    auto_commit: bool,
) -> choscordb_driver_api::DriverError {
    let query = engine
        .execute(
            connection,
            sql.into(),
            QueryOptions {
                auto_commit,
                ..QueryOptions::default()
            },
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match engine.try_event() {
            Some(Event::QueryFailed { query: id, error }) if id == query => return error,
            Some(Event::QueryFinished { query: id, .. }) if id == query => {
                panic!("the statement must fail: {sql}")
            }
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the failure"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn a_clickhouse_connection_refuses_manual_commit() {
    let (mut engine, connection) = connected(Default::default());
    let error = failure(&mut engine, connection, "SELECT 1", false);
    assert_eq!(error.kind, choscordb_driver_api::ErrorKind::Unsupported);
    assert!(error.message.contains("no transactions"), "{error}");
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn a_read_only_clickhouse_connection_rejects_writes_on_the_server() {
    let (mut engine, connection) = connected(choscordb_core::SafetyLevel::ReadOnly);
    for sql in [
        "CREATE TABLE choscordb_read_only (a Int8) ENGINE = Memory",
        "SET readonly = 0",
    ] {
        let error = failure(&mut engine, connection, sql, true);
        assert!(error.message.contains("readonly"), "{sql}: {error}");
    }
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn a_sql_file_and_a_csv_import_fill_clickhouse_tables() {
    let (mut engine, connection) = connected(Default::default());
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("setup.sql");
    std::fs::write(
        &script,
        "# setup\nDROP TABLE IF EXISTS choscordb_file;\nDROP TABLE IF EXISTS choscordb_csv;\nCREATE TABLE choscordb_file (a UInt8) ENGINE = MergeTree ORDER BY a;\nINSERT INTO choscordb_file VALUES (1), (2);\nINSERT INTO choscordb_file VALUES ('x;y');\nINSERT INTO choscordb_file VALUES (3);\n",
    )
    .unwrap();
    engine
        .run_sql_file(
            connection,
            SqlFileRun {
                file: script,
                dialect: SqlDialect::ClickHouse,
                mode: SqlFileMode::ContinueOnError,
            },
        )
        .unwrap();
    let Event::SqlFileFinished {
        statements: 5,
        failed: 1,
        errors,
        ..
    } = until(&mut engine, |event| {
        matches!(
            event,
            Event::SqlFileFinished { .. } | Event::SqlFileFailed { .. }
        )
    })
    else {
        panic!("the script must run five statements and report one failure")
    };
    assert!(errors[0].starts_with("Line 6: "), "{errors:?}");

    let rows = dir.path().join("rows.csv");
    let body: String = (1..=1500)
        .map(|id| format!("{id},\"it's \\ {id}\"\n"))
        .collect();
    std::fs::write(&rows, format!("id,note\n{body}")).unwrap();
    let mapping = |target: &str, source| ImportMapping {
        target: target.into(),
        source,
    };
    let import = engine
        .import_table(
            connection,
            TableImportRequest {
                driver: GridEditDriver::ClickHouse,
                file: ImportFile {
                    path: rows,
                    format: ImportFileFormat::Csv(CsvReadOptions::default()),
                    encoding: ImportEncoding::Utf8,
                },
                target: TableImportTarget::New {
                    qualified_name: "\"choscordb_csv\"".into(),
                },
                mapping: vec![mapping("id", 0), mapping("note", 1)],
                conflict: ImportConflict::Stop,
            },
        )
        .unwrap();
    let event = until(&mut engine, |event| {
        matches!(
            event,
            Event::TableImportFinished { .. } | Event::TableImportFailed { .. }
        )
    });
    assert!(
        matches!(event, Event::TableImportFinished { import: id, rows: 1500, .. } if id == import),
        "{event:?}"
    );
    let error = failure(
        &mut engine,
        connection,
        "SELECT throwIf(count() = 1500 AND countIf(note = concat('it\\'s \\\\ ', id)) = 1500, 'every row arrived') FROM choscordb_csv",
        true,
    );
    assert!(error.message.contains("every row arrived"), "{error}");
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn a_measured_plan_times_each_step_and_a_stop_keeps_the_connection() {
    for safety in [
        choscordb_core::SafetyLevel::Silent,
        choscordb_core::SafetyLevel::ReadOnly,
    ] {
        let (mut engine, connection) = connected(safety);
        measured_plan::times_each_step_and_a_stop_keeps_the_connection(
            &mut engine,
            connection,
            choscordb_sql_language::SqlDialect::ClickHouse,
            (
                "SELECT number % 3 AS k, count() AS c FROM numbers(3000000) GROUP BY k ORDER BY c",
                "SELECT sum(cityHash64(number)) FROM numbers(1000000000000)",
            ),
        );
    }
}

#[test]
#[ignore = "requires a disposable ClickHouse server named by CHOSCORDB_TEST_CLICKHOUSE"]
fn a_data_search_reads_each_type_and_opens_each_match() {
    let fixture = fixture();
    let mut engine = Engine::new(
        Default::default(),
        vec![Arc::new(choscordb_driver_clickhouse::ClickHouseDriver)],
    )
    .unwrap();
    let connection = engine
        .connect_profile(profile(fixture.configuration), Some(fixture.password))
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    for sql in [
        "DROP TABLE IF EXISTS search_typed",
        "CREATE TABLE search_typed (id UInt32, small Int16, amount Decimal(9, 2), code UUID, day Date32, moment DateTime, tags Array(String), feeling Enum('happy' = 1, 'sad 42' = 2), title Nullable(String), low LowCardinality(String)) ENGINE = MergeTree ORDER BY id",
        "INSERT INTO search_typed VALUES (1, 42, 42.5, '00000000-0000-0000-0000-000000000042', '2042-01-01', '2042-01-01 00:00:00', ['x', '42'], 'sad 42', 'Room_42\\'s', 'l42')",
    ] {
        statement(&mut engine, connection, sql);
    }
    let scope = SearchScope {
        schema: None,
        table: Some("search_typed".into()),
    };
    let cases = [
        Case(
            Contains,
            "42",
            "amount code day feeling low moment small tags title",
        ),
        Case(Exact, "00000000-0000-0000-0000-000000000042", "code"),
        Case(Exact, "sad 42", "feeling"),
        Case(Exact, "l42", "low"),
        Case(Contains, "ROOM_42", "title"),
        Case(Exact, "42", "small"),
        Case(Exact, "42.5", "amount"),
        Case(Exact, "Room_42's", "title"),
        Case(Exact, "99999999999999999999", ""),
    ];
    check(&mut engine, connection, scope, &cases);
}
