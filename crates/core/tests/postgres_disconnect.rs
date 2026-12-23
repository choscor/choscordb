use choscordb_core::{
    CsvReadOptions, Engine, Event, HistoryStatus, ImportEncoding, ImportFile, ImportFileFormat,
    ImportMapping, QueryState, TableImportRequest, TableImportTarget,
};
use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, EditBatch, EditStatement, ErrorKind,
    GridEditDriver, ImportConflict, ObjectId, PageSize, QueryOptions, Row, Secret, TlsMode, Value,
};
use choscordb_driver_postgres::PostgresDriver;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn paged() -> QueryOptions {
    QueryOptions {
        page_size: PageSize::new(100).unwrap(),
        ..QueryOptions::default()
    }
}
fn options() -> ConnectionOptions {
    let get =
        |name| std::env::var(name).expect("repository PostgreSQL fixture environment required");
    ConnectionOptions::Postgres {
        proxy: None,
        proxy_secret: None,
        ssh: None,
        host: get("CHOSCORDB_TEST_POSTGRES_HOST"),
        port: get("CHOSCORDB_TEST_POSTGRES_PORT").parse().unwrap(),
        database: get("CHOSCORDB_TEST_POSTGRES_DATABASE"),
        user: get("CHOSCORDB_TEST_POSTGRES_USER"),
        password: Some(Secret::new(get("CHOSCORDB_TEST_POSTGRES_PASSWORD"))),
        ssh_secret: None,
        ssh_private_key: None,
        ssh_jump_secrets: Default::default(),
        ssh_jump_private_keys: Default::default(),
        tls: TlsMode::VerifyFull,
        tls_identity: None,
        root_certificate: Some(get("CHOSCORDB_TEST_POSTGRES_ROOT_CERTIFICATE").into()),
    }
}
fn until(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(event) = engine.try_event() {
            if predicate(&event) {
                return event;
            }
            assert!(
                !matches!(event, Event::ConnectionFailed { .. }),
                "fixture connection failed"
            );
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for engine event"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
async fn sql(connection: &mut dyn Connection, sql: &str) -> Vec<Row> {
    let mut cursor = connection.execute(sql, paged()).await.unwrap();
    let mut rows = Vec::new();
    loop {
        let page = cursor
            .fetch_page(PageSize::new(100).unwrap())
            .await
            .unwrap();
        rows.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    cursor.close().await.unwrap();
    rows
}
#[test]
#[ignore = "requires exclusive disposable PostgreSQL fixture environment"]
fn disconnect_interrupts_blocked_implicit_command() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut blocker = runtime.block_on(PostgresDriver.connect(options())).unwrap();
    let table = format!("choscordb_direct_close_{}", uuid::Uuid::new_v4().simple());
    runtime.block_on(sql(
        &mut *blocker,
        &format!("CREATE TABLE {table}(id integer)"),
    ));
    let mut lock = runtime
        .block_on(blocker.execute(
            &format!("LOCK TABLE {table} IN ACCESS EXCLUSIVE MODE"),
            QueryOptions {
                auto_commit: false,
                ..Default::default()
            },
        ))
        .unwrap();
    runtime
        .block_on(lock.fetch_page(PageSize::default()))
        .unwrap();
    runtime.block_on(lock.close()).unwrap();
    drop(lock);

    let mut engine = Engine::new(Default::default(), vec![Arc::new(PostgresDriver)]).unwrap();
    let connection = engine.connect("postgres", options()).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    let query = engine
        .execute(
            connection,
            format!("VACUUM {table}"),
            QueryOptions::default(),
        )
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::QueryState { query: id, state: QueryState::Running } if *id == query),
    );
    std::thread::sleep(Duration::from_millis(50));
    let started = Instant::now();
    engine.disconnect(connection).unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Disconnected { connection: id } if *id == connection),
    );
    assert!(started.elapsed() < Duration::from_secs(3));

    runtime.block_on(blocker.rollback()).unwrap();
    runtime.block_on(sql(&mut *blocker, &format!("DROP TABLE {table}")));
    runtime.block_on(blocker.close()).unwrap();
}
#[test]
#[ignore = "requires disposable PostgreSQL fixture environment"]
fn suspended_returning_disconnect_rolls_back_before_cursor_finalization() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut setup = runtime.block_on(PostgresDriver.connect(options())).unwrap();
    let table = format!("choscordb_disconnect_{}", uuid::Uuid::new_v4().simple());
    runtime.block_on(sql(
        &mut *setup,
        &format!("CREATE TABLE {table} (id integer PRIMARY KEY, value integer NOT NULL)"),
    ));
    runtime.block_on(sql(
        &mut *setup,
        &format!("INSERT INTO {table} SELECT i, 0 FROM generate_series(1, 300) i"),
    ));
    let mut observed = Vec::new();
    for update in [false, true] {
        for fetch in [false, true] {
            let mut engine =
                Engine::new(Default::default(), vec![Arc::new(PostgresDriver)]).unwrap();
            let connection = engine.connect("postgres", options()).unwrap();
            until(&mut engine, |e| matches!(e, Event::Connected { .. }));
            let statement = if update {
                format!("UPDATE {table} SET value = 1 RETURNING id")
            } else {
                format!(
                    "INSERT INTO {table} SELECT i, 1 FROM generate_series(1001, 1300) i RETURNING id"
                )
            };
            let query = engine.execute(connection, statement, paged()).unwrap();
            until(&mut engine, |e| matches!(e, Event::Schema { .. }));
            if fetch {
                engine.fetch_page(query).unwrap();
                let event = until(&mut engine, |e| matches!(e, Event::Page { .. }));
                if let Event::Page { page, .. } = &event {
                    assert!(page.has_more, "regression requires a suspended portal");
                    assert_eq!(page.rows.len(), 100);
                }
                drop(event);
            }
            engine.disconnect(connection).unwrap();
            until(&mut engine, |e| matches!(e, Event::Disconnected { .. }));
            engine.history_list(10, 0, 1).unwrap();
            let Event::HistoryListed { entries, .. } =
                until(&mut engine, |e| matches!(e, Event::HistoryListed { .. }))
            else {
                unreachable!()
            };
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].status, HistoryStatus::Disconnected);
            let mut reader = runtime.block_on(PostgresDriver.connect(options())).unwrap();
            let rows = runtime.block_on(sql(
                &mut *reader,
                &format!("SELECT count(*)::bigint, sum(value)::bigint FROM {table}"),
            ));
            observed.push(rows);
            runtime.block_on(reader.close()).unwrap();
            runtime.block_on(sql(
                &mut *setup,
                &format!("DELETE FROM {table} WHERE id > 300"),
            ));
            runtime.block_on(sql(&mut *setup, &format!("UPDATE {table} SET value = 0")));
        }
    }
    runtime.block_on(sql(&mut *setup, &format!("DROP TABLE {table}")));
    runtime.block_on(setup.close()).unwrap();
    for rows in observed {
        assert_eq!(
            rows,
            vec![vec![Value::Integer(300), Value::Integer(0)]],
            "disconnect committed suspended RETURNING writes"
        );
    }
}

fn import_request(path: std::path::PathBuf, table: i64) -> TableImportRequest {
    TableImportRequest {
        driver: GridEditDriver::Postgres,
        file: ImportFile {
            path,
            format: ImportFileFormat::Csv(CsvReadOptions::default()),
            encoding: ImportEncoding::Utf8,
        },
        target: TableImportTarget::Existing {
            object: ObjectId(format!("pg:relation:{table}")),
        },
        mapping: vec![ImportMapping {
            target: "id".into(),
            source: 0,
        }],
        conflict: ImportConflict::Stop,
    }
}
fn end_a_session_in_its_commit(
    columns: &str,
    start: impl FnOnce(&mut Engine, choscordb_driver_api::Handle, &str, i64),
    finished: impl Fn(&Event) -> bool,
) -> Event {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut other = runtime.block_on(PostgresDriver.connect(options())).unwrap();
    let name = format!("choscordb_commit_loss_{}", uuid::Uuid::new_v4().simple());
    for statement in [
        format!("CREATE TABLE {name} ({columns})"),
        format!(
            "CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(30); RETURN NULL; END $$"
        ),
        format!(
            "CREATE CONSTRAINT TRIGGER slow_commit AFTER INSERT ON {name} DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION {name}()"
        ),
    ] {
        runtime.block_on(sql(other.as_mut(), &statement));
    }
    let oid = runtime.block_on(sql(
        other.as_mut(),
        &format!("SELECT '{name}'::regclass::oid::bigint"),
    ));
    let Value::Integer(oid) = oid[0][0] else {
        panic!("expected a relation oid")
    };
    let mut engine = Engine::new(Default::default(), vec![Arc::new(PostgresDriver)]).unwrap();
    let connection = engine.connect("postgres", options()).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    start(&mut engine, connection, &name, oid);
    let deadline = Instant::now() + Duration::from_secs(15);
    while runtime
        .block_on(sql(
            other.as_mut(),
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE wait_event = 'PgSleep' AND query = 'COMMIT'",
        ))
        .is_empty()
    {
        assert!(Instant::now() < deadline, "the commit did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    let event = until(&mut engine, finished);
    until(&mut engine, |event| {
        matches!(event, Event::Disconnected { .. })
    });
    for statement in [
        format!("DROP TABLE {name}"),
        format!("DROP FUNCTION {name}()"),
    ] {
        runtime.block_on(sql(other.as_mut(), &statement));
    }
    event
}
#[test]
#[ignore = "requires disposable live PostgreSQL fixture"]
fn a_session_that_ends_during_the_commit_of_grid_edits_has_an_unknown_outcome() {
    let event = end_a_session_in_its_commit(
        "id integer",
        |engine, connection, name, _| {
            let batch = EditBatch {
                statements: vec![EditStatement {
                    sql: format!("INSERT INTO {name} VALUES (1)"),
                    params: vec![],
                    expected_rows: Some(1),
                }],
            };
            engine.apply_edit_batch(connection, batch, None, 7).unwrap();
        },
        |event| matches!(event, Event::EditApplied { .. } | Event::EditFailed { .. }),
    );
    assert!(
        matches!(&event, Event::EditFailed { request_token: 7, error, .. } if error.kind == ErrorKind::OutcomeUnknown),
        "{event:?}"
    );
}
#[test]
#[ignore = "requires disposable live PostgreSQL fixture"]
fn a_session_that_ends_during_the_commit_of_an_import_has_an_unknown_outcome() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("rows.csv");
    std::fs::write(&path, "id\n1\n2\n").unwrap();
    let event = end_a_session_in_its_commit(
        "id integer PRIMARY KEY",
        |engine, connection, _, oid| {
            engine
                .import_table(connection, import_request(path, oid))
                .unwrap();
        },
        |event| {
            matches!(
                event,
                Event::TableImportFinished { .. } | Event::TableImportFailed { .. }
            )
        },
    );
    assert!(
        matches!(&event, Event::TableImportFailed { error, .. } if error.kind == ErrorKind::OutcomeUnknown),
        "{event:?}"
    );
}
