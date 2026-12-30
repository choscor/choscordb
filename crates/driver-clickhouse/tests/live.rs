use choscordb_driver_api::*;
use choscordb_driver_clickhouse::ClickHouseDriver;
use std::time::{Duration, Instant};
#[path = "support/server.rs"]
mod server;
use server::{BUDGET, connect, drain, failure, options, rows};

struct Database(String);

async fn database(connection: &mut dyn Connection, name: &str) -> Database {
    let name = format!("choscordb_{name}_{}", std::process::id());
    rows(connection, &format!("DROP DATABASE IF EXISTS {name}")).await;
    rows(connection, &format!("CREATE DATABASE {name}")).await;
    Database(name)
}

impl Database {
    fn id(&self, kind: &str, name: &str) -> ObjectId {
        ObjectId(format!("clickhouse:{kind}:{}:{name}", self.0))
    }
    async fn drop(self, connection: &mut dyn Connection) {
        rows(connection, &format!("DROP DATABASE {}", self.0)).await;
        connection.close().await.unwrap();
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn names(objects: &[SchemaObject]) -> Vec<&str> {
    objects.iter().map(|object| object.name.as_str()).collect()
}

fn property<'a>(object: &'a SchemaObject, name: &str) -> Option<&'a str> {
    object
        .properties
        .iter()
        .find(|property| property.name == name)
        .map(|property| property.value.as_str())
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn values_keep_their_types() {
    let mut connection = connect().await;
    let mut cursor = connection
        .execute_bounded(
            "SELECT 'x\\ty\\\\n' AS s, CAST(NULL AS Nullable(Int32)) AS n, 18446744073709551615 AS big, toDecimal64(1.5, 2) AS d, true AS b, toDate('2024-02-29') AS day, toDateTime64('2024-02-29 01:02:03.004', 3, 'UTC') AS at, [1, 2] AS list, unhex('ff00') AS raw, 1.25 AS r, '{\"a\":1}'::JSON AS j, toUUID('61f0c404-5cb3-11e7-907b-a6006ad3dba0') AS u",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let decimal = cursor.columns()[3].clone();
    assert_eq!(decimal.database_type, "Decimal(18, 2)");
    assert_eq!((decimal.precision, decimal.scale), (Some(18), Some(2)));
    assert_eq!(cursor.columns()[1].nullable, Some(true));
    assert_eq!(cursor.columns()[6].timezone.as_deref(), Some("UTC"));
    let found = drain(&mut *cursor).await.unwrap();
    assert!(
        found
            == vec![vec![
                text("x\ty\\n"),
                Value::Null,
                Value::Decimal("18446744073709551615".into()),
                Value::Decimal("1.5".into()),
                Value::Bool(true),
                Value::Date("2024-02-29".into()),
                Value::Timestamp("2024-02-29 01:02:03.004".into()),
                text("[1,2]"),
                Value::Binary(vec![255, 0]),
                Value::Real(1.25),
                Value::Json("{\"a\":1}".into()),
                Value::Uuid("61f0c404-5cb3-11e7-907b-a6006ad3dba0".into()),
            ]]
    );
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn scripts_share_one_session_and_report_changed_rows() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "script").await;
    let mut cursor = connection
        .execute_bounded(
            &format!(
                "USE {}; CREATE TABLE t (a UInt8) ENGINE = MergeTree ORDER BY a; INSERT INTO t VALUES (1), (2); SELECT count() FROM t; CREATE TEMPORARY TABLE x (v String); INSERT INTO x VALUES ('a;b');",
                database.0
            ),
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    let mut sets = Vec::new();
    loop {
        let found = drain(&mut *cursor).await.unwrap();
        sets.push((found, cursor.summary().affected_rows));
        if !cursor.next_result_set().await.unwrap() {
            break;
        }
    }
    assert_eq!(sets.len(), 6);
    assert_eq!(sets[2].1, Some(2));
    assert!(sets[3].0 == vec![vec![Value::Integer(2)]]);
    assert!(rows(&mut *connection, "SELECT v FROM x").await == vec![vec![text("a;b")]]);
    let list = connection.list_databases().await.unwrap();
    assert_eq!(list.current, database.0);
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn each_statement_runs_in_the_database_of_the_connection() {
    let mut first = connect().await;
    let database = database(&mut *first, "chosen").await;
    let mut chosen = options();
    if let ConnectionOptions::ClickHouse {
        database: catalog, ..
    } = &mut chosen
    {
        *catalog = database.0.clone();
    }
    let mut connection = ClickHouseDriver.connect(chosen).await.unwrap();
    for _ in 0..3 {
        let current = rows(&mut *connection, "SELECT currentDatabase()").await;
        assert!(current == vec![vec![text(&database.0)]]);
    }
    connection.close().await.unwrap();
    database.drop(&mut *first).await;
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn a_failure_in_the_stream_reaches_the_reader() {
    let mut connection = connect().await;
    let error = failure(
        &mut *connection,
        "SELECT number, throwIf(number = 200000, 'stopped here') FROM numbers(300000) SETTINGS max_block_size = 1000",
    )
    .await;
    assert_eq!(error.kind, ErrorKind::Query);
    assert!(error.message.contains("stopped here"), "{}", error.message);
    assert_eq!(error.vendor_code.as_deref(), Some("395"));
    let error = failure(&mut *connection, "SELEC 1").await;
    assert!(
        error.message.starts_with("Syntax error"),
        "{}",
        error.message
    );
    assert!(rows(&mut *connection, "SELECT 1").await == vec![vec![Value::Integer(1)]]);
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn an_explicit_format_shows_its_text() {
    let mut connection = connect().await;
    let mut cursor = connection
        .execute_bounded(
            "SELECT number AS n FROM numbers(2) FORMAT JSONEachRow",
            QueryOptions::default(),
            BUDGET,
        )
        .await
        .unwrap();
    assert_eq!(cursor.columns()[0].name, "JSONEachRow");
    let found = drain(&mut *cursor).await.unwrap();
    assert!(found == vec![vec![text("{\"n\":0}")], vec![text("{\"n\":1}")]]);
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn cancel_and_timeout_stop_the_statement_on_the_server() {
    let mut connection = connect().await;
    let mut observer = connect().await;
    rows(&mut *connection, "SET max_threads = 3").await;
    let running = "SELECT count() FROM system.processes WHERE query LIKE '%choscordb_slow%' AND query NOT LIKE '%processes%'";
    let slow = "SELECT count() AS choscordb_slow FROM numbers_mt(1000000000000) WHERE NOT ignore(sipHash64(number))";
    let cancel = connection.cancellation_handle();
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        cancel.cancel().await
    });
    let started = Instant::now();
    let error = failure(&mut *connection, slow).await;
    stopper.await.unwrap().unwrap();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert_eq!(error.message, "ClickHouse query cancelled");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        rows(&mut *connection, "SELECT getSetting('max_threads')").await
            == vec![vec![Value::Integer(3)]],
        "the session settings must survive a cancellation"
    );
    assert!(rows(&mut *observer, running).await == vec![vec![Value::Integer(0)]]);
    let options = QueryOptions {
        timeout: Some(Duration::from_millis(300)),
        ..Default::default()
    };
    let mut result = connection.execute_bounded(slow, options, BUDGET).await;
    let error = match &mut result {
        Err(error) => error.clone(),
        Ok(cursor) => drain(&mut **cursor).await.unwrap_err(),
    };
    assert_eq!(error.kind, ErrorKind::Timeout);
    drop(result);
    assert!(rows(&mut *connection, "SELECT 5").await == vec![vec![Value::Integer(5)]]);
    assert!(rows(&mut *observer, running).await == vec![vec![Value::Integer(0)]]);
    observer.close().await.unwrap();
    connection.close().await.unwrap();
    assert_eq!(
        failure(&mut *connection, "SELECT 1").await.kind,
        ErrorKind::Disconnected
    );
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn connection_failures_are_typed() {
    async fn refused(options: ConnectionOptions) -> DriverError {
        match ClickHouseDriver.connect(options).await {
            Err(error) => error,
            Ok(_) => panic!("the connection must fail"),
        }
    }
    let error = refused(server::options_with(TlsMode::Prefer, Some("wrong"))).await;
    assert_eq!(error.kind, ErrorKind::Authentication);
    let error = refused(server::options_with(TlsMode::Require, None)).await;
    assert_eq!(error.kind, ErrorKind::Tls);
    let mut options = server::options_with(TlsMode::Disable, None);
    if let ConnectionOptions::ClickHouse { database, .. } = &mut options {
        *database = "choscordb_missing".into();
    }
    let error = refused(options).await;
    assert_eq!(error.kind, ErrorKind::Connection);
    assert!(error.message.contains("choscordb_missing"));
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn read_only_sessions_and_transactions() {
    let mut connection = connect().await;
    let lock = connection.read_only_session_sql().unwrap();
    rows(&mut *connection, lock).await;
    let error = failure(&mut *connection, "CREATE DATABASE choscordb_never").await;
    assert_eq!(error.vendor_code.as_deref(), Some("164"));
    assert_eq!(connection.transaction_state().await.unwrap(), Some(false));
    assert_eq!(
        connection.commit().await.unwrap_err().kind,
        ErrorKind::Unsupported
    );
    connection.ping().await.unwrap();
    connection.close().await.unwrap();
}

async fn fixture(connection: &mut dyn Connection, name: &str) -> Database {
    let database = database(connection, name).await;
    let schema = &database.0;
    for sql in [
        format!(
            "CREATE TABLE {schema}.events (id UInt32, at DateTime('UTC'), kind Enum8('view' = 1, 'click' = 2), note Nullable(String) COMMENT 'Free text', total Float64 DEFAULT 1.5, day Date MATERIALIZED toDate(at), INDEX by_note note TYPE bloom_filter GRANULARITY 2) ENGINE = MergeTree PARTITION BY toYYYYMM(at) ORDER BY (id, at) COMMENT 'Site events'"
        ),
        format!(
            "CREATE VIEW {schema}.clicks AS SELECT id FROM {schema}.events WHERE kind = 'click'"
        ),
        format!(
            "CREATE MATERIALIZED VIEW {schema}.daily ENGINE = SummingMergeTree ORDER BY day AS SELECT toDate(at) AS day, count() AS n FROM {schema}.events GROUP BY day"
        ),
        format!(
            "CREATE DICTIONARY {schema}.lookup (id UInt64, note String) PRIMARY KEY id SOURCE(CLICKHOUSE(QUERY 'SELECT 1 AS id, \\'a\\' AS note')) LAYOUT(FLAT()) LIFETIME(0)"
        ),
        format!("CREATE FUNCTION IF NOT EXISTS {schema}_twice AS (x) -> x * 2"),
    ] {
        rows(connection, &sql).await;
    }
    database
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn the_catalog_lists_databases_groups_and_columns() {
    let mut connection = connect().await;
    let database = fixture(&mut *connection, "catalog").await;
    let schema = database.0.clone();
    let roots = connection.load_metadata(None).await.unwrap();
    assert!(names(&roots).contains(&schema.as_str()));
    assert!(
        names(&roots)[roots.len() - 3..].contains(&"system"),
        "system databases come last"
    );
    let parent = ObjectId(format!("clickhouse:schema:{schema}"));
    let groups = connection
        .load_metadata(Some(parent.clone()))
        .await
        .unwrap();
    assert_eq!(
        names(&groups),
        [
            "Tables",
            "Views",
            "Materialized views",
            "Dictionaries",
            "Functions"
        ]
    );
    let mut found = Vec::new();
    for group in &groups[..4] {
        let members = connection
            .load_metadata(Some(group.id.clone()))
            .await
            .unwrap();
        found.extend(
            members
                .iter()
                .map(|object| (object.name.clone(), object.kind.clone())),
        );
    }
    assert_eq!(
        found,
        [
            ("events".to_owned(), ObjectKind::Table),
            ("clicks".to_owned(), ObjectKind::View),
            ("daily".to_owned(), ObjectKind::View),
            ("lookup".to_owned(), ObjectKind::View),
        ],
        "the storage table of the materialized view stays hidden"
    );
    let functions = connection
        .load_metadata(Some(groups[4].id.clone()))
        .await
        .unwrap();
    let function = functions
        .iter()
        .find(|function| function.name == format!("{schema}_twice"))
        .unwrap();
    let ddl = connection.object_ddl(&function.id).await.unwrap();
    assert!(ddl.contains("CREATE FUNCTION"), "{ddl}");
    let table = database.id("table", "events");
    let children = connection.load_metadata(Some(table.clone())).await.unwrap();
    assert_eq!(
        names(&children),
        [
            "id", "at", "kind", "note", "total", "day", "PRIMARY", "by_note"
        ]
    );
    assert_eq!(property(&children[1], PRIMARY_KEY_POSITION), Some("2"));
    assert_eq!(property(&children[3], "Comment"), Some("Free text"));
    assert_eq!(property(&children[4], "Default"), Some("1.5"));
    assert_eq!(
        property(&children[6], "Definition"),
        Some("PRIMARY KEY (id, at)")
    );
    let page = connection
        .load_metadata_page(Some(table.clone()), 2, 2)
        .await
        .unwrap();
    assert_eq!(names(&page.objects), ["kind", "note"]);
    assert_eq!(page.next_offset, Some(4));
    for (kind, name, expected) in [
        ("table", "events", "CREATE TABLE"),
        ("view", "clicks", "CREATE VIEW"),
        ("matview", "daily", "CREATE MATERIALIZED VIEW"),
        ("dictionary", "lookup", "CREATE DICTIONARY"),
        ("index", "events:by_note", "ADD INDEX"),
    ] {
        let ddl = connection
            .object_ddl(&database.id(kind, name))
            .await
            .unwrap();
        assert!(ddl.contains(expected) && ddl.contains('\n'), "{ddl}");
    }
    for object in [parent, table] {
        let graph = connection.load_object_graph(&object).await.unwrap();
        assert_eq!(graph.tables.len(), 1);
        assert_eq!(graph.tables[0].columns.len(), 6);
        assert!(graph.edges.is_empty());
    }
    let missing = connection
        .load_metadata(Some(database.id("table", "gone")))
        .await
        .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::StaleHandle);
    rows(&mut *connection, &format!("DROP FUNCTION {schema}_twice")).await;
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn table_pages_cover_each_row_once() {
    let mut connection = connect().await;
    let database = database(&mut *connection, "pages").await;
    let schema = &database.0;
    rows(
        &mut *connection,
        &format!("CREATE TABLE {schema}.t (same UInt8, n UInt32) ENGINE = MergeTree ORDER BY same"),
    )
    .await;
    for part in 0..3 {
        rows(
            &mut *connection,
            &format!("INSERT INTO {schema}.t SELECT 1, number + {part} * 100 FROM numbers(100)"),
        )
        .await;
    }
    let mut cursor = connection
        .open_object(&database.id("table", "t"), &ObjectDataTime::Current, BUDGET)
        .await
        .unwrap();
    let mut found = Vec::new();
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::new(100).unwrap(), BUDGET)
            .await
            .unwrap();
        found.extend(page.rows.into_iter().map(|row| match row[1] {
            Value::Integer(number) => number,
            _ => panic!("an integer"),
        }));
        if !page.has_more {
            break;
        }
    }
    found.sort_unstable();
    assert_eq!(found, (0..300).collect::<Vec<i64>>());
    cursor.close().await.unwrap();
    database.drop(&mut *connection).await;
}

fn insert(sql: String, params: Vec<Value>) -> EditStatement {
    EditStatement {
        sql,
        params,
        expected_rows: Some(1),
    }
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn inserted_rows_are_saved_together() {
    let mut connection = connect().await;
    let database = fixture(&mut *connection, "edit").await;
    let schema = &database.0;
    let table = database.id("table", "events");
    let target = connection.inspect_edit_target(&table).await.unwrap();
    assert!(target.key_columns.is_empty() && inserts_allowed(&target.reason));
    assert_eq!(target.columns.len(), 6);
    assert!(target.columns[5].generated);
    let sql = format!("SELECT id FROM {schema}.events");
    let query = connection
        .inspect_edit_query(&sql, vec!["id".into()])
        .await
        .unwrap();
    assert!(query.reason.contains("only add rows"));
    let cells = connection
        .inspect_result_cells(
            None,
            &format!("SELECT kind FROM {schema}.events"),
            vec!["kind".into()],
        )
        .await
        .unwrap();
    assert_eq!(cells[0].enum_choices, ["view", "click"]);
    let head = format!("INSERT INTO \"{schema}\".\"events\" (\"id\", \"at\", \"kind\", \"note\")");
    let row = |id: &str, note: Value| {
        insert(
            format!("{head} VALUES (?, ?, ?, ?)"),
            vec![
                text(id),
                Value::Timestamp("2024-05-06 07:08:09".into()),
                text("click"),
                note,
            ],
        )
    };
    let saved = connection
        .apply_edit_batch(EditBatch {
            statements: vec![
                row("1", text("it's \\ a \"test\"\n?")),
                row("2", Value::Null),
                insert(
                    format!("INSERT INTO \"{schema}\".\"events\" (\"id\") VALUES (DEFAULT)"),
                    vec![],
                ),
            ],
        })
        .await
        .unwrap();
    assert_eq!(saved.affected_rows, [1, 1, 1]);
    assert!(
        rows(
            &mut *connection,
            &format!("SELECT id, note, total FROM {schema}.events ORDER BY id DESC")
        )
        .await
            == vec![
                vec![Value::Integer(2), Value::Null, Value::Real(1.5)],
                vec![
                    Value::Integer(1),
                    text("it's \\ a \"test\"\n?"),
                    Value::Real(1.5)
                ],
                vec![Value::Integer(0), Value::Null, Value::Real(1.5)],
            ]
    );
    let error = connection
        .apply_edit_batch(EditBatch {
            statements: vec![row("3", Value::Null), row("many", Value::Null)],
        })
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Query);
    assert!(!error.message.contains("stay in the table"));
    let error = connection
        .apply_edit_batch(EditBatch {
            statements: vec![
                row("4", Value::Null),
                insert(
                    format!("INSERT INTO \"{schema}\".\"events\" (\"id\") VALUES (?)"),
                    vec![Value::Null],
                ),
            ],
        })
        .await
        .unwrap_err();
    assert!(
        error.message.contains("the first 1 rows stay"),
        "{}",
        error.message
    );
    assert_eq!(error.failed_statement, Some(1));
    assert!(
        rows(
            &mut *connection,
            &format!("SELECT count() FROM {schema}.events")
        )
        .await
            == vec![vec![Value::Integer(4)]]
    );
    let error = connection
        .apply_edit_batch(EditBatch {
            statements: vec![insert(
                format!("DELETE FROM {schema}.events WHERE 1"),
                vec![],
            )],
        })
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
    rows(&mut *connection, &format!("DROP FUNCTION {schema}_twice")).await;
    database.drop(&mut *connection).await;
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn plans_name_the_table_and_do_not_run() {
    let mut connection = connect().await;
    let plan = connection
        .explain_plan_rows("SELECT name FROM system.tables ORDER BY name;")
        .await
        .unwrap()
        .unwrap();
    assert!(plan.len() > 1);
    assert!(
        plan.iter()
            .any(|row| matches!(&row[1], Value::Text(step) if step.starts_with("ReadFrom")))
    );
    let error = connection
        .explain_plan_rows("INSERT INTO system.one VALUES (1)")
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Query);
    connection.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable ClickHouse server"]
async fn a_row_over_the_line_limit_leaves_the_session_ready() {
    let mut connection = connect().await;
    rows(&mut *connection, "SET max_threads = 3").await;
    let error = failure(
        &mut *connection,
        "SELECT repeat('x', 1000000), arrayMap(part -> repeat('y', 1000000), range(300)) FROM numbers(100000) SETTINGS max_block_size = 1",
    )
    .await;
    assert_eq!(error.kind, ErrorKind::ResourceLimit);
    assert!(
        rows(&mut *connection, "SELECT getSetting('max_threads')").await
            == vec![vec![Value::Integer(3)]]
    );
    connection.close().await.unwrap();
}
