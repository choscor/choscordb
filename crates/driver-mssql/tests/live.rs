#[path = "support/server.rs"]
mod server;

use choscordb_driver_api::*;
use choscordb_driver_mssql::SqlServerDriver;
use server::{BUDGET, connect, drain, failure, options, options_with, rows, text, unique};
use std::time::{Duration, Instant};

const LONG_QUERY: &str = "WAITFOR DELAY '00:00:30'";

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn pages_split_large_results_without_loss() {
    let mut connection = connect().await;
    let mut cursor = connection
        .execute_bounded(
            "SELECT TOP 2500 ROW_NUMBER() OVER (ORDER BY (SELECT NULL)) AS n, REPLICATE('x', 100) AS pad FROM sys.all_columns a CROSS JOIN sys.all_columns b",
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
#[ignore = "requires disposable SQL Server fixture"]
async fn values_map_to_typed_cells() {
    let mut connection = connect().await;
    for (expression, database_type, expected) in [
        ("CAST(255 AS tinyint)", "tinyint", Value::Integer(255)),
        (
            "CAST(-32768 AS smallint)",
            "smallint",
            Value::Integer(-32768),
        ),
        ("CAST(-7 AS int)", "int", Value::Integer(-7)),
        (
            "CAST(9223372036854775807 AS bigint)",
            "bigint",
            Value::Integer(i64::MAX),
        ),
        ("CAST(1 AS bit)", "bit", Value::Bool(true)),
        ("CAST(1.5 AS real)", "real", Value::Real(1.5)),
        ("CAST(0.1 AS float)", "float", Value::Real(0.1)),
        (
            "CAST(-12345678901234567890.123456789 AS decimal(38,9))",
            "decimal(38,9)",
            Value::Decimal("-12345678901234567890.123456789".into()),
        ),
        (
            "CAST(-0.05 AS numeric(5,2))",
            "numeric(5,2)",
            Value::Decimal("-0.05".into()),
        ),
        (
            "CAST(-922337203685477.5808 AS money)",
            "money",
            Value::Decimal("-922337203685477.5808".into()),
        ),
        (
            "CAST(214748.3647 AS smallmoney)",
            "smallmoney",
            Value::Decimal("214748.3647".into()),
        ),
        (
            "CAST('0001-01-01' AS date)",
            "date",
            Value::Date("0001-01-01".into()),
        ),
        (
            "CAST('9999-12-31' AS date)",
            "date",
            Value::Date("9999-12-31".into()),
        ),
        (
            "CAST('23:59:59.1234567' AS time(7))",
            "time(7)",
            Value::Time("23:59:59.1234567".into()),
        ),
        (
            "CAST('10:20:30' AS time(0))",
            "time(0)",
            Value::Time("10:20:30".into()),
        ),
        (
            "CAST('2024-02-29 01:02:03.1234567' AS datetime2(7))",
            "datetime2(7)",
            Value::Timestamp("2024-02-29 01:02:03.1234567".into()),
        ),
        (
            "CAST('1753-01-01T00:00:00.997' AS datetime)",
            "datetime",
            Value::Timestamp("1753-01-01 00:00:00.997".into()),
        ),
        (
            "CAST('2024-02-29 10:30:00' AS smalldatetime)",
            "smalldatetime",
            Value::Timestamp("2024-02-29 10:30:00".into()),
        ),
        (
            "CAST('2024-03-01 01:30:00.500 -05:30' AS datetimeoffset(3))",
            "datetimeoffset(3)",
            Value::Timestamp("2024-03-01 01:30:00.500 -05:30".into()),
        ),
        (
            "CAST('6F9619FF-8B86-D011-B42D-00C04FC964FF' AS uniqueidentifier)",
            "uniqueidentifier",
            Value::Uuid("6f9619ff-8b86-d011-b42d-00c04fc964ff".into()),
        ),
        (
            "CAST(N'héllo 界' AS nvarchar(20))",
            "nvarchar(20)",
            text("héllo 界"),
        ),
        ("CAST('abc' AS char(5))", "char(5)", text("abc  ")),
        ("CAST('界' AS varchar(20))", "varchar(20)", text("界")),
        ("CAST('long' AS varchar(max))", "varchar(max)", text("long")),
        (
            "CAST(0x00FF10 AS varbinary(8))",
            "varbinary(8)",
            Value::Binary(vec![0, 255, 16]),
        ),
        ("CAST('<a>1</a>' AS xml)", "xml", text("<a>1</a>")),
        ("CAST(NULL AS int)", "int", Value::Null),
        ("CAST(NULL AS nvarchar(max))", "nvarchar(max)", Value::Null),
    ] {
        let mut cursor = connection
            .execute_bounded(
                &format!("SELECT {expression} AS cell"),
                QueryOptions::default(),
                BUDGET,
            )
            .await
            .unwrap_or_else(|error| panic!("{expression}: {}", error.message));
        assert_eq!(
            cursor.columns()[0].database_type,
            database_type,
            "{expression}"
        );
        let found = drain(&mut *cursor).await.unwrap();
        assert_eq!(found, vec![vec![expected]], "{expression}");
        cursor.close().await.unwrap();
    }
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn special_types_have_readable_cells() {
    let mut connection = connect().await;
    let found = rows(
        &mut *connection,
        "SELECT CAST(CAST(42 AS int) AS sql_variant), CAST(N'x' AS sql_variant), geography::Point(1, 2, 4326).ToString(), CAST('/1/' AS hierarchyid).ToString(), @@DBTS",
    )
    .await;
    for (cell, expected) in found[0].iter().zip(["42", "x"]) {
        assert_eq!(
            *cell,
            Value::FallbackText {
                text: expected.into(),
                database_type: "sql_variant".into()
            }
        );
    }
    assert_eq!(found[0][2], text("POINT (2 1)"));
    assert_eq!(found[0][3], text("/1/"));
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn go_batches_return_each_result_with_its_messages() {
    let mut connection = connect().await;
    let table = unique("batches");
    let script = format!(
        "CREATE TABLE {table} (id int);\nGO\nINSERT INTO {table} VALUES (1);\nGO 3\nSELECT count(*) FROM {table};\nPRINT 'after';\nSELECT 'second' AS label;\nGO\nDROP TABLE {table};\nGO"
    );
    let mut cursor = connection
        .execute_bounded(&script, QueryOptions::default(), BUDGET)
        .await
        .unwrap();
    let mut results = Vec::new();
    loop {
        let columns = cursor.columns().len();
        let found = drain(&mut *cursor).await.unwrap();
        results.push((columns, found, cursor.summary()));
        if !cursor.next_result_set().await.unwrap() {
            break;
        }
    }
    cursor.close().await.unwrap();
    let grids: Vec<_> = results.iter().filter(|result| result.0 > 0).collect();
    assert_eq!(results[0].2.affected_rows, Some(3));
    assert_eq!(grids[0].1, vec![vec![Value::Integer(3)]]);
    assert_eq!(grids[1].1, vec![vec![text("second")]]);
    assert!(
        results
            .iter()
            .any(|result| result.2.warnings.contains(&"after".to_owned()))
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn a_failed_statement_keeps_the_session_and_names_the_line() {
    let mut connection = connect().await;
    rows(&mut *connection, "CREATE TABLE #kept (id int)").await;
    let error = failure(&mut *connection, "SELECT 1;\nSELECT * FROM no_such_table").await;
    assert_eq!(error.kind, ErrorKind::Query);
    assert_eq!(error.vendor_code.as_deref(), Some("208"));
    assert!(error.message.contains("no_such_table"), "{}", error.message);
    assert!(error.message.contains("ine 2"), "{}", error.message);
    let syntax = failure(&mut *connection, "SELEC 1").await;
    assert_eq!(syntax.kind, ErrorKind::Query);
    assert_eq!(
        rows(&mut *connection, "SELECT count(*) FROM #kept").await,
        vec![vec![Value::Integer(0)]]
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn manual_transactions_commit_and_roll_back() {
    let mut connection = connect().await;
    let table = unique("manual");
    rows(&mut *connection, &format!("CREATE TABLE {table} (id int)")).await;
    let manual = QueryOptions {
        auto_commit: false,
        ..Default::default()
    };
    for (commit, expected) in [(false, 0), (true, 1)] {
        let mut cursor = connection
            .execute_bounded(
                &format!("INSERT INTO {table} VALUES (1)"),
                manual.clone(),
                BUDGET,
            )
            .await
            .unwrap();
        drain(&mut *cursor).await.unwrap();
        cursor.close().await.unwrap();
        assert_eq!(connection.transaction_state().await.unwrap(), Some(true));
        if commit {
            connection.commit().await.unwrap();
        } else {
            connection.rollback().await.unwrap();
        }
        assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
        assert_eq!(
            rows(&mut *connection, &format!("SELECT count(*) FROM {table}")).await,
            vec![vec![Value::Integer(expected)]]
        );
    }
    connection.commit().await.unwrap();
    connection.rollback().await.unwrap();
    rows(&mut *connection, &format!("DROP TABLE {table}")).await;
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn a_running_query_cancels_and_times_out_and_keeps_the_session() {
    let mut connection = connect().await;
    rows(&mut *connection, "CREATE TABLE #kept (id int)").await;
    let started = Instant::now();
    let cancel = connection.cancellation_handle();
    let request = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        cancel.cancel().await
    });
    let cancelled = failure(&mut *connection, LONG_QUERY).await;
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    request.await.unwrap().unwrap();
    let timed_out = match connection
        .execute_bounded(
            LONG_QUERY,
            QueryOptions {
                timeout: Some(Duration::from_millis(300)),
                ..Default::default()
            },
            BUDGET,
        )
        .await
    {
        Err(error) => error,
        Ok(mut cursor) => drain(&mut *cursor).await.unwrap_err(),
    };
    assert_eq!(timed_out.kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(
        rows(&mut *connection, "SELECT count(*) FROM #kept").await,
        vec![vec![Value::Integer(0)]]
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn closing_an_unfinished_result_frees_the_session() {
    let mut connection = connect().await;
    let started = Instant::now();
    let mut cursor = connection
        .execute_bounded(
            "SELECT a.object_id FROM sys.all_columns a CROSS JOIN sys.all_columns b CROSS JOIN sys.all_columns c",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let page = cursor
        .fetch_page_bounded(PageSize::default(), BUDGET)
        .await
        .unwrap();
    assert!(page.has_more);
    cursor.close().await.unwrap();
    assert_eq!(
        rows(&mut *connection, "SELECT 5").await,
        vec![vec![Value::Integer(5)]]
    );
    assert!(started.elapsed() < Duration::from_secs(15));
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn sibling_sessions_are_independent() {
    let mut connection = connect().await;
    let sessions = connection.sibling_sessions().unwrap();
    let mut sibling = sessions.open().await.unwrap();
    let id = rows(&mut *connection, "SELECT @@SPID").await;
    assert_ne!(id, rows(&mut *sibling, "SELECT @@SPID").await);
    connection.close().await.unwrap();
    assert_eq!(
        rows(&mut *sibling, "SELECT 3").await,
        vec![vec![Value::Integer(3)]]
    );
    sibling.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn the_database_list_names_the_current_database() {
    let mut connection = connect().await;
    let list = connection.list_databases().await.unwrap();
    let ConnectionOptions::SqlServer { database, .. } = options() else {
        unreachable!()
    };
    assert_eq!(list.current, database);
    for name in [database.as_str(), "master"] {
        assert!(list.choices.iter().any(|choice| choice.target == name));
    }
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn failed_logins_are_typed_errors() {
    let error = SqlServerDriver
        .connect(options_with(TlsMode::Prefer, Some("wrong")))
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Authentication);
    let mut missing = options();
    if let ConnectionOptions::SqlServer { database, .. } = &mut missing {
        *database = "no_such_database".into();
    }
    let error = SqlServerDriver.connect(missing).await.err().unwrap();
    assert!(
        error.message.contains("no_such_database"),
        "{}",
        error.message
    );
    let mut closed = options();
    if let ConnectionOptions::SqlServer { port, .. } = &mut closed {
        *port = 1;
    }
    let error = SqlServerDriver.connect(closed).await.err().unwrap();
    assert_eq!(error.kind, ErrorKind::Connection);
}

#[tokio::test]
#[ignore = "requires disposable SQL Server fixture"]
async fn encryption_modes_follow_the_tls_choice() {
    let encrypted = "SELECT encrypt_option FROM sys.dm_exec_connections WHERE session_id = @@SPID";
    for (mode, expected) in [(TlsMode::Prefer, "FALSE"), (TlsMode::Require, "TRUE")] {
        let mut connection = SqlServerDriver
            .connect(options_with(mode, None))
            .await
            .unwrap();
        assert_eq!(
            rows(&mut *connection, encrypted).await,
            vec![vec![text(expected)]]
        );
        connection.close().await.unwrap();
    }
    let error = SqlServerDriver
        .connect(options_with(TlsMode::VerifyFull, None))
        .await
        .err()
        .expect("the self-signed certificate of the fixture must not verify");
    assert_eq!(error.kind, ErrorKind::Tls);
    assert_eq!(
        error.message,
        "The server certificate is not signed by a trusted authority. Add its authority to the system certificates."
    );
    let error = SqlServerDriver
        .connect(options_with(TlsMode::VerifyCa, None))
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}
