use choscordb_core::{ConnectionProfile, Engine, Event, PostgresTls, ProfileConfiguration};
use choscordb_driver_api::{PageSize, QueryOptions, Secret, TlsMode, Value};
#[path = "../../driver-mysql/tests/support/server.rs"]
mod server;
use std::time::{Duration, Instant};

fn server_profile() -> ProfileConfiguration {
    let (host, port, database, user) = (
        "127.0.0.1".into(),
        server::port(),
        "choscordb_test".into(),
        "root".into(),
    );
    let tls = PostgresTls {
        mode: TlsMode::Disable,
        client_identity_path: None,
        client_key_path: None,
        root_certificate_path: None,
    };
    if server::mariadb() {
        ProfileConfiguration::Mariadb {
            proxy: None,
            ssh: None,
            host,
            port,
            database,
            user,
            tls,
        }
    } else {
        ProfileConfiguration::Mysql {
            proxy: None,
            ssh: None,
            host,
            port,
            database,
            user,
            tls,
        }
    }
}

fn paged() -> QueryOptions {
    QueryOptions {
        page_size: PageSize::new(100).unwrap(),
        ..QueryOptions::default()
    }
}
fn until(engine: &mut Engine, predicate: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(event) = engine.try_event() {
            if predicate(&event) {
                return event;
            }
            match &event {
                Event::ConnectionFailed { error, .. } | Event::QueryFailed { error, .. } => {
                    panic!("MySQL fixture operation failed: {error}")
                }
                _ => {}
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for MySQL engine event"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires disposable MySQL server on localhost:33306"]
fn mysql_profile_connects_streams_typed_rows_and_disconnects_through_engine() {
    let mut engine = Engine::new(Default::default(), vec![server::driver()]).unwrap();
    let connection = engine
        .connect_profile(
            ConnectionProfile {
                id: "mysql-fixture".into(),
                name: "MySQL fixture".into(),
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
                configuration: server_profile(),
                row_limit: 0,
                assistant: Default::default(),
            },
            Some(Secret::new("choscordb-test-password")),
        )
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    );
    let query = engine.execute(connection,
        "SELECT 42 AS answer, 'hello' AS greeting, NULL AS absent UNION ALL SELECT 7, 'goodbye', NULL".into(),
        paged()).unwrap();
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
        ["answer", "greeting", "absent"]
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
            vec![Value::Integer(42), Value::Text("hello".into()), Value::Null],
            vec![
                Value::Integer(7),
                Value::Text("goodbye".into()),
                Value::Null
            ]
        ]
    );
    assert!(!page.has_more);
    engine.disconnect(connection).unwrap();
    loop {
        let event = until(&mut engine, |event| {
            matches!(event,
            Event::Disconnected { connection: id } if *id == connection)
                || matches!(event, Event::QueryFailed { query: id, error } if *id == query && error.kind == choscordb_driver_api::ErrorKind::Disconnected)
        });
        if matches!(event, Event::Disconnected { .. }) {
            break;
        }
    }
}

#[test]
#[ignore = "requires disposable MySQL server on localhost:33306"]
fn cancelling_slow_mysql_object_is_prompt_and_preserves_main_session() {
    use choscordb_core::QueryState;
    use choscordb_driver_api::{ErrorKind, ObjectDataTime, ObjectId};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let options = || server::options(TlsMode::Disable);
    let view = format!("choscordb_slow_{}", uuid::Uuid::new_v4().simple());
    let mut setup = runtime
        .block_on(server::driver().connect(options()))
        .unwrap();
    runtime
        .block_on(setup.execute(
            &format!("CREATE VIEW `{view}` AS SELECT SLEEP(30) AS sleeping_value"),
            paged(),
        ))
        .unwrap();
    let mut engine = Engine::new(Default::default(), vec![server::driver()]).unwrap();
    let connection = engine.connect(server::driver().id(), options()).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    let query = engine
        .open_object_data(
            connection,
            ObjectId(format!(r#"["choscordb_test","{view}"]"#)),
            ObjectDataTime::Current,
            paged(),
        )
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::QueryState { query: id, state: QueryState::Running } if *id == query),
    );
    engine.fetch_page(query).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    engine.cancel(query).unwrap();
    loop {
        if let Some(Event::QueryFailed { query: id, error }) = engine.try_event() {
            assert_eq!(id, query);
            assert_eq!(error.kind, ErrorKind::Cancelled);
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "MySQL object cancellation did not settle promptly"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let query = engine
        .execute(connection, "SELECT 29".into(), paged())
        .unwrap();
    until(
        &mut engine,
        |event| matches!(event, Event::Schema { query: id, .. } if *id == query),
    );
    engine.fetch_page(query).unwrap();
    let Event::Page { page, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Page { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(page.rows, vec![vec![Value::Integer(29)]]);
    engine.disconnect(connection).unwrap();
    loop {
        let event = until(&mut engine, |event| {
            matches!(event,
            Event::Disconnected { connection: id } if *id == connection)
                || matches!(event, Event::QueryFailed { query: id, error } if *id == query && error.kind == choscordb_driver_api::ErrorKind::Disconnected)
        });
        if matches!(event, Event::Disconnected { .. }) {
            break;
        }
    }
    runtime
        .block_on(setup.execute(&format!("DROP VIEW `{view}`"), paged()))
        .unwrap();
    runtime.block_on(setup.close()).unwrap();
}

fn direct_engine() -> (Engine, choscordb_driver_api::ConnectionId) {
    let mut engine = Engine::new(Default::default(), vec![server::driver()]).unwrap();
    let connection = engine
        .connect(server::driver().id(), server::options(TlsMode::Disable))
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::Connected { .. }));
    (engine, connection)
}

#[test]
#[ignore = "requires disposable MySQL server on localhost:33306"]
fn mysql_script_results_advance_with_new_schema_and_pages() {
    let (mut engine, connection) = direct_engine();
    let query = engine
        .execute(
            connection,
            "SELECT 11 AS first_answer; SELECT 'second' AS second_answer".into(),
            QueryOptions {
                timeout: Some(Duration::from_secs(1)),
                ..paged()
            },
        )
        .unwrap();
    let Event::Schema { columns, .. } = until(&mut engine, |e| matches!(e, Event::Schema { .. }))
    else {
        unreachable!()
    };
    assert_eq!(columns[0].name, "first_answer");
    engine.fetch_page_at(query, 0).unwrap();
    let Event::StoredPage { page, .. } =
        until(&mut engine, |e| matches!(e, Event::StoredPage { .. }))
    else {
        unreachable!()
    };
    assert_eq!(page.rows, vec![vec![Value::Integer(11)]]);
    let Event::QueryFinished { summary, .. } =
        until(&mut engine, |e| matches!(e, Event::QueryFinished { .. }))
    else {
        unreachable!()
    };
    assert!(summary.has_more_results);
    std::thread::sleep(Duration::from_millis(1100));
    let second = engine.next_result_set(query).unwrap();
    assert_ne!(second, query);
    let Event::Schema { columns, .. } = until(
        &mut engine,
        |e| matches!(e, Event::Schema { query, .. } if *query == second),
    ) else {
        unreachable!()
    };
    assert_eq!(columns[0].name, "second_answer");
    engine.fetch_page_at(second, 0).unwrap();
    let Event::StoredPage { page, .. } = until(
        &mut engine,
        |e| matches!(e, Event::StoredPage { query, .. } if *query == second),
    ) else {
        unreachable!()
    };
    assert_eq!(page.rows, vec![vec![Value::Text("second".into())]]);
    engine.fetch_page_at(query, 0).unwrap();
    let Event::StoredPage { page, .. } = until(
        &mut engine,
        |e| matches!(e, Event::StoredPage { query: q, .. } if *q == query),
    ) else {
        unreachable!()
    };
    assert_eq!(page.rows, vec![vec![Value::Integer(11)]]);
}

#[test]
#[ignore = "requires disposable MySQL server on localhost:33306"]
fn mysql_metadata_continuation_reaches_later_schemas() {
    let (mut engine, connection) = direct_engine();
    engine
        .load_metadata_page(connection, None, 801, 0, 1)
        .unwrap();
    let Event::Metadata {
        objects,
        offset,
        next_offset,
        request_token,
        ..
    } = until(&mut engine, |e| matches!(e, Event::Metadata { .. }))
    else {
        unreachable!()
    };
    assert_eq!(request_token, 801);
    assert_eq!(offset, 0);
    assert_eq!(objects.len(), 1);
    let first = objects[0].name.clone();
    let next = next_offset.expect("fixture has multiple schemas");
    engine
        .load_metadata_page(connection, None, 802, next, 1)
        .unwrap();
    let Event::Metadata {
        objects,
        offset,
        request_token,
        ..
    } = until(&mut engine, |e| matches!(e, Event::Metadata { .. }))
    else {
        unreachable!()
    };
    assert_eq!(request_token, 802);
    assert_eq!(offset, 1);
    assert_eq!(objects.len(), 1);
    assert_ne!(objects[0].name, first);
}

#[test]
#[ignore = "requires disposable MySQL server on localhost:33306"]
fn a_mariadb_connection_to_mysql_connects_with_a_notice() {
    if server::mariadb() {
        eprintln!("skipped: the server is MariaDB");
        return;
    }
    let mut engine = Engine::new(
        Default::default(),
        vec![std::sync::Arc::new(choscordb_driver_mysql::MariadbDriver)],
    )
    .unwrap();
    let options = choscordb_driver_api::ConnectionOptions::Mariadb {
        proxy: None,
        proxy_secret: None,
        host: "127.0.0.1".into(),
        port: server::port(),
        database: "choscordb_test".into(),
        user: "root".into(),
        password: Some(Secret::new("choscordb-test-password")),
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls: TlsMode::Disable,
        root_certificate: None,
        tls_identity: None,
        ssh: None,
    };
    let connection = engine.connect("mariadb", options).unwrap();
    let Event::Connected { notices, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Connected { connection: id, .. } if *id == connection),
    ) else {
        unreachable!()
    };
    assert_eq!(
        notices,
        ["This server is MySQL; use a MySQL connection for MySQL behavior"]
    );
    let query = engine
        .execute(
            connection,
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_NAME = 'TABLES'".into(),
            paged(),
        )
        .unwrap();
    engine.fetch_page(query).unwrap();
    let Event::Page { page, .. } = until(
        &mut engine,
        |event| matches!(event, Event::Page { query: id, .. } if *id == query),
    ) else {
        unreachable!()
    };
    assert_eq!(page.rows, vec![vec![Value::Text("TABLES".into())]]);
}

fn apply_object_action(
    engine: &mut Engine,
    connection: choscordb_driver_api::ConnectionId,
    action: choscordb_core::ObjectAction,
    table: &str,
    new_name: &str,
) {
    let statement = choscordb_core::prepare_object_action(
        action,
        "mysql",
        "table",
        &format!("[\"choscordb_test\",\"{table}\"]"),
        "",
        new_name,
        "",
    )
    .unwrap();
    engine
        .apply_ddl(connection, statement.statements, 7)
        .unwrap();
    match until(engine, |e| {
        matches!(e, Event::EditApplied { .. } | Event::EditFailed { .. })
    }) {
        Event::EditApplied { request_token, .. } => assert_eq!(request_token, 7),
        Event::EditFailed { error, .. } => panic!("{action:?} failed: {error}"),
        _ => unreachable!(),
    }
}

fn single_number(
    engine: &mut Engine,
    connection: choscordb_driver_api::ConnectionId,
    sql: &str,
) -> Value {
    let query = engine.execute(connection, sql.into(), paged()).unwrap();
    until(engine, |e| matches!(e, Event::Schema { .. }));
    engine.fetch_page_at(query, 0).unwrap();
    let Event::StoredPage { page, .. } = until(engine, |e| matches!(e, Event::StoredPage { .. }))
    else {
        unreachable!()
    };
    until(engine, |e| matches!(e, Event::QueryFinished { .. }));
    page.rows[0][0].clone()
}

#[test]
#[ignore = "requires disposable MySQL server on localhost:33306"]
fn mysql_object_actions_clone_truncate_rename_and_drop_a_table() {
    use choscordb_core::ObjectAction;
    let (mut engine, connection) = direct_engine();
    let setup = [
        "DROP TABLE IF EXISTS action_source, action_copy, action_renamed",
        "CREATE TABLE action_source (id INT PRIMARY KEY)",
        "INSERT INTO action_source VALUES (1), (2)",
    ];
    engine
        .apply_ddl(connection, setup.map(String::from).to_vec(), 3)
        .unwrap();
    until(&mut engine, |e| matches!(e, Event::EditApplied { .. }));
    let clone = ObjectAction::from_code("clone", false, false, true).unwrap();
    apply_object_action(
        &mut engine,
        connection,
        clone,
        "action_source",
        "action_copy",
    );
    assert_eq!(
        single_number(&mut engine, connection, "SELECT COUNT(*) FROM action_copy"),
        Value::Integer(2)
    );
    let truncate = ObjectAction::from_code("truncate", false, false, false).unwrap();
    apply_object_action(&mut engine, connection, truncate, "action_copy", "");
    assert_eq!(
        single_number(&mut engine, connection, "SELECT COUNT(*) FROM action_copy"),
        Value::Integer(0)
    );
    apply_object_action(
        &mut engine,
        connection,
        ObjectAction::Rename,
        "action_copy",
        "action_renamed",
    );
    apply_object_action(
        &mut engine,
        connection,
        ObjectAction::Drop,
        "action_renamed",
        "",
    );
    apply_object_action(
        &mut engine,
        connection,
        ObjectAction::Drop,
        "action_source",
        "",
    );
    assert_eq!(
        single_number(
            &mut engine,
            connection,
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = 'choscordb_test' AND table_name LIKE 'action\\_%'"
        ),
        Value::Integer(0)
    );
}
