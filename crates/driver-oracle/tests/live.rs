#[path = "support/server.rs"]
mod server;

use choscordb_driver_api::*;
use choscordb_driver_oracle::OracleDriver;
use server::{BUDGET, options, rows, unique_table};
use std::time::Duration;

const LONG_QUERY: &str = "SELECT count(*) FROM all_objects a, all_objects b, all_objects c";

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn bounded_results_keep_types_and_resume_after_a_small_budget() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let table = unique_table();
    rows(
        &mut *connection,
        &format!("CREATE TABLE {table} (id NUMBER(19), label VARCHAR2(32))"),
        true,
    )
    .await;
    for budget in [0, 1] {
        let error = connection
            .execute_bounded(
                &format!("INSERT INTO {table} VALUES (1, 'unwanted')"),
                QueryOptions::default(),
                budget,
            )
            .await
            .err()
            .expect("invalid schema budget must reject writes");
        assert_eq!(error.kind, ErrorKind::ResourceLimit);
    }
    assert_eq!(
        rows(
            &mut *connection,
            &format!("SELECT count(*) FROM {table}"),
            true
        )
        .await,
        vec![vec![Value::Integer(0)]]
    );
    rows(
        &mut *connection,
        &format!(
            "INSERT INTO {table} SELECT -7, 'alpha' FROM dual UNION ALL SELECT 42, NULL FROM dual UNION ALL SELECT 9007199254740993, '界' FROM dual;"
        ),
        true,
    )
    .await;
    let mut cursor = connection
        .execute_bounded(
            &format!("SELECT id, label FROM {table} ORDER BY id"),
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    assert_eq!(
        cursor
            .columns()
            .iter()
            .map(|column| (column.name.as_str(), column.database_type.as_str()))
            .collect::<Vec<_>>(),
        vec![("ID", "NUMBER(19)"), ("LABEL", "VARCHAR2(32)")]
    );
    for budget in [0, 1] {
        assert_eq!(
            cursor
                .fetch_page_bounded(PageSize::default(), budget)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::ResourceLimit
        );
    }
    let page = cursor
        .fetch_page_bounded(PageSize::default(), BUDGET)
        .await
        .unwrap();
    assert_eq!(
        page.rows,
        vec![
            vec![Value::Integer(-7), Value::Text("alpha".into())],
            vec![Value::Integer(42), Value::Null],
            vec![Value::Integer(9007199254740993), Value::Text("界".into())]
        ]
    );
    assert!(!page.has_more);
    cursor.close().await.unwrap();
    let mut completed = connection
        .execute_bounded(
            &format!("UPDATE {table} SET label = 'updated' WHERE id = 42"),
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    assert_eq!(completed.summary().affected_rows, Some(1));
    let empty = completed
        .fetch_page_bounded(PageSize::default(), BUDGET)
        .await
        .unwrap();
    assert!(empty.rows.is_empty());
    assert!(!empty.has_more);
    completed.close().await.unwrap();
    rows(&mut *connection, &format!("DROP TABLE {table} PURGE"), true).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn pages_split_large_results_without_loss() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let mut cursor = connection
        .execute_bounded(
            "SELECT level AS n, rpad('x', 100, 'x') AS pad FROM dual CONNECT BY level <= 2500",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let mut seen = Vec::new();
    let mut pages = 0;
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::new(1000).unwrap(), BUDGET)
            .await
            .unwrap();
        assert!(page.estimated_bytes() <= BUDGET);
        assert_eq!(page.index, pages);
        pages += 1;
        seen.extend(page.rows.into_iter().map(|row| row[0].clone()));
        if !page.has_more {
            break;
        }
    }
    assert!(pages > 3, "a 64 KiB budget must split 2,500 wide rows");
    assert_eq!(seen, (1..=2500).map(Value::Integer).collect::<Vec<_>>());
    cursor.close().await.unwrap();
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn values_map_to_typed_cells() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let row = rows(
        &mut *connection,
        "SELECT 1.5 AS d, CAST(2.25 AS BINARY_DOUBLE) AS r, DATE '2024-02-29' AS dt, \
         TIMESTAMP '2024-02-29 10:11:12.5' AS ts, HEXTORAW('DEADBEEF') AS raw_value, \
         TO_CLOB('long text') AS c, TO_BLOB(HEXTORAW('0102')) AS b, \
         INTERVAL '1 02:03:04' DAY TO SECOND AS ds, CAST(NULL AS VARCHAR2(1)) AS n FROM dual",
        true,
    )
    .await
    .remove(0);
    assert_eq!(
        row,
        vec![
            Value::Decimal("1.5".into()),
            Value::Real(2.25),
            Value::Timestamp("2024-02-29 00:00:00".into()),
            Value::Timestamp("2024-02-29 10:11:12.500000000".into()),
            Value::Binary(vec![0xde, 0xad, 0xbe, 0xef]),
            Value::Text("long text".into()),
            Value::Binary(vec![1, 2]),
            Value::Text("+01 02:03:04.000000".into()),
            Value::Null,
        ]
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn a_failed_statement_keeps_the_session() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let missing = connection
        .execute_bounded(
            "SELECT * FROM choscor_missing_table",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .err()
        .unwrap();
    assert_eq!(missing.kind, ErrorKind::Query);
    assert_eq!(missing.vendor_code.as_deref(), Some("ORA-00942"));
    let plsql = connection
        .execute_bounded(
            "BEGIN raise_application_error(-20001, 'boom'); END;",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .err()
        .unwrap();
    assert_eq!(plsql.vendor_code.as_deref(), Some("ORA-20001"));
    assert_eq!(
        rows(&mut *connection, "SELECT 2 FROM dual;", true).await,
        vec![vec![Value::Integer(2)]]
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn invalid_plsql_reports_a_compilation_warning() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let name = unique_table();
    let mut cursor = connection
        .execute_bounded(
            &format!("CREATE OR REPLACE PROCEDURE {name} AS BEGIN NULL END;\n/\n"),
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let warnings = cursor.summary().warnings;
    assert!(
        warnings.iter().any(|warning| warning.contains("ORA-24344")),
        "{warnings:?}"
    );
    cursor.close().await.unwrap();
    rows(&mut *connection, &format!("DROP PROCEDURE {name}"), true).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn manual_transactions_commit_roll_back_and_close_rolls_back() {
    let table = unique_table();
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    rows(
        &mut *connection,
        &format!("CREATE TABLE {table} (id NUMBER)"),
        true,
    )
    .await;
    assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
    rows(
        &mut *connection,
        &format!("INSERT INTO {table} VALUES (1)"),
        false,
    )
    .await;
    assert_eq!(connection.transaction_state().await.unwrap(), Some(true));
    connection.rollback().await.unwrap();
    assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
    rows(
        &mut *connection,
        &format!("INSERT INTO {table} VALUES (2)"),
        false,
    )
    .await;
    connection.commit().await.unwrap();
    rows(
        &mut *connection,
        &format!("INSERT INTO {table} VALUES (3)"),
        false,
    )
    .await;
    let pending = connection
        .execute_bounded("SELECT 7 FROM dual", QueryOptions::default(), BUDGET)
        .await
        .unwrap();
    connection.close().await.unwrap();
    drop(pending);
    assert_eq!(
        connection
            .execute_bounded("SELECT 1 FROM dual", QueryOptions::default(), BUDGET)
            .await
            .err()
            .unwrap()
            .kind,
        ErrorKind::Disconnected
    );
    let mut fresh = OracleDriver.connect(options()).await.unwrap();
    assert_eq!(
        rows(
            &mut *fresh,
            &format!("SELECT id FROM {table} ORDER BY id"),
            true
        )
        .await,
        vec![vec![Value::Integer(2)]]
    );
    rows(&mut *fresh, &format!("DROP TABLE {table} PURGE"), true).await;
    fresh.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn cancellation_targets_the_next_execution_only() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let stale = connection.cancellation_handle();
    rows(&mut *connection, "SELECT 17 FROM dual", true).await;
    stale.cancel().await.unwrap();
    assert_eq!(
        rows(&mut *connection, "SELECT 29 FROM dual", true).await,
        vec![vec![Value::Integer(29)]]
    );
    connection.cancellation_handle().cancel().await.unwrap();
    let error = connection
        .execute_bounded("SELECT 41 FROM dual", QueryOptions::default(), BUDGET)
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert_eq!(
        rows(&mut *connection, "SELECT 53 FROM dual", true).await,
        vec![vec![Value::Integer(53)]]
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn a_running_query_cancels_and_times_out_on_the_server() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let handle = connection.cancellation_handle();
    let started = std::time::Instant::now();
    let (outcome, ()) = tokio::join!(
        connection.execute_bounded(LONG_QUERY, QueryOptions::default(), BUDGET),
        async {
            tokio::time::sleep(Duration::from_millis(800)).await;
            handle.cancel().await.unwrap();
        }
    );
    assert_eq!(outcome.err().unwrap().kind, ErrorKind::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(30));
    let timed_out = connection
        .execute_bounded(
            LONG_QUERY,
            QueryOptions {
                timeout: Some(Duration::from_millis(800)),
                ..Default::default()
            },
            BUDGET,
        )
        .await
        .err()
        .unwrap();
    assert_eq!(timed_out.kind, ErrorKind::Timeout);
    assert_eq!(
        rows(&mut *connection, "SELECT 5 FROM dual", true).await,
        vec![vec![Value::Integer(5)]]
    );
    connection.ping().await.unwrap();
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn schema_preflight_preserves_the_open_cursor_and_the_token() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let mut live = connection
        .execute_bounded("SELECT 73 FROM dual", QueryOptions::default(), BUDGET)
        .await
        .unwrap();
    let cancel = connection.cancellation_handle();
    for budget in [0, 1] {
        let error = connection
            .execute_bounded(
                "SELECT 83 FROM dual",
                QueryOptions {
                    auto_commit: false,
                    ..Default::default()
                },
                budget,
            )
            .await
            .err()
            .unwrap();
        assert_eq!(error.kind, ErrorKind::ResourceLimit);
        assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
    }
    assert_eq!(
        live.fetch_page_bounded(PageSize::default(), BUDGET)
            .await
            .unwrap()
            .rows,
        vec![vec![Value::Integer(73)]]
    );
    live.close().await.unwrap();
    cancel.cancel().await.unwrap();
    assert_eq!(
        connection
            .execute_bounded("SELECT 97 FROM dual", QueryOptions::default(), BUDGET)
            .await
            .err()
            .unwrap()
            .kind,
        ErrorKind::Cancelled
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn a_read_only_session_rejects_writes() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let sql = connection.read_only_session_sql().unwrap();
    rows(&mut *connection, sql, true).await;
    let table = unique_table();
    let error = connection
        .execute_bounded(
            &format!("CREATE TABLE {table} (id NUMBER)"),
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Query, "{}", error.message);
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn sibling_sessions_are_independent() {
    let mut connection = OracleDriver.connect(options()).await.unwrap();
    let mut sibling = connection.sibling_sessions().unwrap().open().await.unwrap();
    let sid = "SELECT sys_context('USERENV', 'SID') FROM dual";
    assert_ne!(
        rows(&mut *connection, sid, true).await,
        rows(&mut *sibling, sid, true).await
    );
    sibling.close().await.unwrap();
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable oracle fixture"]
async fn wrong_credentials_are_an_authentication_error() {
    let ConnectionOptions::Oracle {
        host,
        port,
        service,
        user,
        ..
    } = options()
    else {
        unreachable!()
    };
    let error = OracleDriver
        .connect(ConnectionOptions::Oracle {
            proxy: None,
            proxy_secret: None,
            host,
            port,
            service,
            user,
            password: Some(Secret::new("not-the-password")),
            ssh_secret: None,
            ssh_jump_secrets: Default::default(),
            ssh_private_key: None,
            ssh_jump_private_keys: Default::default(),
            tls: TlsMode::Disable,
            root_certificate: None,
            tls_identity: None,
            ssh: None,
        })
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Authentication);
    assert_eq!(error.vendor_code.as_deref(), Some("ORA-01017"));
}
