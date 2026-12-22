use choscordb_driver_api::*;
use std::time::{Duration, Instant};
#[path = "support/engine.rs"]
mod engine;
use engine::{drain, driver, memory, options, query};

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

async fn script(connection: &mut dyn Connection, statements: &[&str]) {
    for statement in statements {
        query(connection, statement)
            .await
            .unwrap_or_else(|error| panic!("{statement}: {}", error.message));
    }
}

async fn failure(connection: &mut dyn Connection, sql: &str) -> DriverError {
    match query(connection, sql).await {
        Ok(rows) => panic!("{sql} returned {rows:?}"),
        Err(error) => error,
    }
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn each_type_keeps_its_exact_value() {
    let mut db = memory().await;
    script(&mut *db, &["CREATE TYPE mood AS ENUM ('sad', 'happy')"]).await;
    let cases = [
        ("true", "BOOLEAN", Value::Bool(true)),
        ("(-128)::TINYINT", "TINYINT", Value::Integer(-128)),
        ("65535::USMALLINT", "USMALLINT", Value::Integer(65_535)),
        (
            "18446744073709551615::UBIGINT",
            "UBIGINT",
            Value::Decimal("18446744073709551615".into()),
        ),
        (
            "(-170141183460469231731687303715884105727)::HUGEINT",
            "HUGEINT",
            Value::Decimal("-170141183460469231731687303715884105727".into()),
        ),
        (
            "340282366920938463463374607431768211455::UHUGEINT",
            "UHUGEINT",
            Value::Decimal("340282366920938463463374607431768211455".into()),
        ),
        ("0.1::FLOAT", "FLOAT", Value::Real(0.1)),
        ("1e300::DOUBLE", "DOUBLE", Value::Real(1e300)),
        (
            "(-1.5)::DECIMAL(4,2)",
            "DECIMAL(4,2)",
            Value::Decimal("-1.50".into()),
        ),
        (
            "1.005::DECIMAL(9,3)",
            "DECIMAL(9,3)",
            Value::Decimal("1.005".into()),
        ),
        (
            "12345678901.25::DECIMAL(18,2)",
            "DECIMAL(18,2)",
            Value::Decimal("12345678901.25".into()),
        ),
        (
            "(-0.00000000000000000001)::DECIMAL(38,20)",
            "DECIMAL(38,20)",
            Value::Decimal("-0.00000000000000000001".into()),
        ),
        ("'short'", "VARCHAR", text("short")),
        ("'twelve bytes'", "VARCHAR", text("twelve bytes")),
        (
            "'more than twelve bytes 界'",
            "VARCHAR",
            text("more than twelve bytes 界"),
        ),
        ("'\\x00\\xFF'::BLOB", "BLOB", Value::Binary(vec![0, 255])),
        (
            "DATE '2024-02-29'",
            "DATE",
            Value::Date("2024-02-29".into()),
        ),
        (
            "'0044-03-15 (BC)'::DATE",
            "DATE",
            Value::Date("0044-03-15 (BC)".into()),
        ),
        ("'infinity'::DATE", "DATE", Value::Date("infinity".into())),
        (
            "TIME '23:59:59.5'",
            "TIME",
            Value::Time("23:59:59.5".into()),
        ),
        (
            "TIMESTAMP '1969-12-31 23:59:59.999999'",
            "TIMESTAMP",
            Value::Timestamp("1969-12-31 23:59:59.999999".into()),
        ),
        (
            "'-infinity'::TIMESTAMP",
            "TIMESTAMP",
            Value::Timestamp("-infinity".into()),
        ),
        (
            "'2024-01-02 03:04:05'::TIMESTAMP_S",
            "TIMESTAMP_S",
            Value::Timestamp("2024-01-02 03:04:05".into()),
        ),
        (
            "'2024-01-02 03:04:05.120'::TIMESTAMP_MS",
            "TIMESTAMP_MS",
            Value::Timestamp("2024-01-02 03:04:05.12".into()),
        ),
        (
            "'2024-01-02 03:04:05.000000001'::TIMESTAMP_NS",
            "TIMESTAMP_NS",
            Value::Timestamp("2024-01-02 03:04:05.000000001".into()),
        ),
        (
            "'f47ac10b-58cc-4372-a567-0e02b2c3d479'::UUID",
            "UUID",
            Value::Uuid("f47ac10b-58cc-4372-a567-0e02b2c3d479".into()),
        ),
        ("'{\"a\":1}'::JSON", "JSON", Value::Json("{\"a\":1}".into())),
        ("NULL::INTEGER", "INTEGER", Value::Null),
        ("'happy'::mood", "ENUM('sad', 'happy')", text("happy")),
        ("[1, NULL, 3]", "INTEGER[]", text("[1, NULL, 3]")),
        (
            "{'a': 1, 'b': 'x'}",
            "STRUCT(a INTEGER, b VARCHAR)",
            text("{'a': 1, 'b': x}"),
        ),
        ("INTERVAL 3 DAY", "INTERVAL", text("3 days")),
        ("'101'::BIT", "BIT", text("101")),
        ("'1100110011'::BIT", "BIT", text("1100110011")),
        (
            "'01:02:03.5+05:30'::TIMETZ",
            "TIME WITH TIME ZONE",
            Value::Time("01:02:03.5+05:30".into()),
        ),
        (
            "'01:02:03-08'::TIMETZ",
            "TIME WITH TIME ZONE",
            Value::Time("01:02:03-08:00".into()),
        ),
        (
            "'2024-01-02 03:04:05+02'::TIMESTAMPTZ",
            "TIMESTAMP WITH TIME ZONE",
            Value::Timestamp("2024-01-02 01:04:05+00:00".into()),
        ),
        ("NULL", "NULL", Value::Null),
        ("[1, 2]::INTEGER[2]", "INTEGER[2]", text("[1, 2]")),
        (
            "[[1], [], NULL, [2, 3]]",
            "INTEGER[][]",
            text("[[1], [], NULL, [2, 3]]"),
        ),
        (
            "map{'a b': 1, 'c,d': NULL}",
            "MAP(VARCHAR, INTEGER)",
            text("{a b=1, 'c,d'=NULL}"),
        ),
        ("row(1, 'x')", "TUPLE(INTEGER, VARCHAR)", text("(1, x)")),
        (
            "{'x y': [{'k': DATE '2024-01-01'}], 'u': union_value(n := 1)}",
            "STRUCT(\"x y\" STRUCT(k DATE)[], u UNION(n INTEGER))",
            text("{'x y': [{'k': 2024-01-01}], 'u': 1}"),
        ),
        ("['{\"a\":1}'::JSON]", "JSON[]", text("[{\"a\":1}]")),
    ];
    for (expression, database_type, expected) in cases {
        let mut cursor = db
            .execute(
                &format!("SELECT {expression} AS v"),
                QueryOptions::default(),
            )
            .await
            .unwrap_or_else(|error| panic!("{expression}: {}", error.message));
        assert_eq!(cursor.columns()[0].name, "v");
        assert_eq!(cursor.columns()[0].database_type, database_type);
        assert_eq!(drain(&mut *cursor).await.unwrap(), vec![vec![expected]]);
    }
    let fallback = query(&mut *db, "SELECT union_value(k := 5) AS v")
        .await
        .unwrap();
    assert!(matches!(&fallback[0][0], Value::FallbackText { text, .. } if text == "5"));
    let unavailable = query(&mut *db, "SELECT 5::VARIANT AS v").await.unwrap();
    assert!(matches!(&unavailable[0][0], Value::Unavailable { .. }));
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn nested_values_keep_the_order_and_the_column_names() {
    let mut db = memory().await;
    let mut cursor = db
        .execute(
            "SELECT i AS a, [i] AS a, i % 3 AS \"we \"\"ird\" FROM range(5000) t(i) ORDER BY i DESC; -- done",
            QueryOptions::default(),
        )
        .await
        .unwrap();
    let names: Vec<_> = cursor.columns().iter().map(|c| c.name.clone()).collect();
    assert_eq!(names, ["a", "a", "we \"ird"]);
    let rows = drain(&mut *cursor).await.unwrap();
    assert_eq!(rows.len(), 5000);
    for (row, expected) in rows.iter().zip((0..5000).rev()) {
        assert_eq!(row[0], Value::Integer(expected));
        assert_eq!(row[1], text(&format!("[{expected}]")));
    }
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_large_result_streams_and_stops_quickly() {
    let mut db = memory().await;
    let started = Instant::now();
    let mut cursor = db
        .execute(
            "SELECT i, repeat('x', 100) FROM range(100000000000) t(i)",
            QueryOptions::default(),
        )
        .await
        .unwrap();
    for index in 0..3 {
        let page = cursor.fetch_page(PageSize::default()).await.unwrap();
        assert_eq!(page.index, index);
        assert!(page.has_more);
    }
    let metadata = db.load_metadata(None).await.unwrap();
    assert!(metadata.iter().any(|schema| schema.name == "main"));
    assert!(
        cursor
            .fetch_page(PageSize::default())
            .await
            .unwrap()
            .has_more
    );
    cursor.close().await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(
        query(&mut *db, "SELECT 1").await.unwrap(),
        vec![vec![Value::Integer(1)]]
    );
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_later_statement_closes_an_unread_result_with_a_clear_error() {
    let mut db = memory().await;
    let mut cursor = db
        .execute("SELECT i FROM range(1000000) t(i)", QueryOptions::default())
        .await
        .unwrap();
    cursor.fetch_page(PageSize::default()).await.unwrap();
    query(&mut *db, "SELECT 1").await.unwrap();
    let error = cursor.fetch_page(PageSize::default()).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::StaleHandle);
    cursor.close().await.unwrap();
    db.close().await.unwrap();
}

const SLOW: &str =
    "SELECT count(*) FROM range(10000000) a(i), range(1000000) b(j) WHERE (i * j) % 7 = 3";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the DuckDB engine"]
async fn cancel_and_timeout_stop_a_running_query() {
    let mut db = memory().await;
    let cancel = db.cancellation_handle();
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel().await
    });
    let started = Instant::now();
    assert_eq!(failure(&mut *db, SLOW).await.kind, ErrorKind::Cancelled);
    stopper.await.unwrap().unwrap();
    let limited = QueryOptions {
        timeout: Some(Duration::from_millis(200)),
        ..Default::default()
    };
    let mut cursor = db.execute(SLOW, limited).await;
    let error = match &mut cursor {
        Ok(cursor) => drain(&mut **cursor).await.unwrap_err(),
        Err(error) => error.clone(),
    };
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(
        query(&mut *db, "SELECT 2").await.unwrap(),
        vec![vec![Value::Integer(2)]]
    );
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn transaction_state_follows_each_statement() {
    let mut db = memory().await;
    script(&mut *db, &["CREATE TABLE t (id INTEGER PRIMARY KEY)"]).await;
    assert_eq!(db.transaction_state().await.unwrap(), Some(false));
    for (start, end, expected) in [
        ("BEGIN", "ROLLBACK", 0),
        ("/* note */ start transaction", "-- save\ncommit", 1),
        ("BEGIN TRANSACTION", "END", 2),
        ("BEGIN", "ABORT", 2),
    ] {
        script(&mut *db, &[start, "INSERT INTO t SELECT count(*) FROM t"]).await;
        let idle = db.idle_transaction_state().await.unwrap().unwrap();
        assert!(idle.active && idle.write_pending, "{start}");
        script(&mut *db, &[end]).await;
        assert_eq!(db.transaction_state().await.unwrap(), Some(false), "{end}");
        assert_eq!(
            query(&mut *db, "SELECT count(*) FROM t").await.unwrap(),
            vec![vec![Value::Integer(expected)]]
        );
    }
    assert!(
        failure(&mut *db, "COMMIT")
            .await
            .message
            .contains("no transaction is active")
    );
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_commit_after_an_error_reports_that_nothing_was_saved() {
    let mut db = memory().await;
    script(&mut *db, &["CREATE TABLE t (id INTEGER PRIMARY KEY)"]).await;
    for typed in [true, false] {
        script(&mut *db, &["BEGIN", "INSERT INTO t VALUES (1)"]).await;
        let duplicate = failure(&mut *db, "INSERT INTO t VALUES (1)").await;
        assert_eq!(duplicate.vendor_code.as_deref(), Some("Constraint"));
        assert_eq!(db.transaction_state().await.unwrap(), Some(true));
        let error = if typed {
            failure(&mut *db, "COMMIT").await
        } else {
            db.commit().await.unwrap_err()
        };
        assert!(error.message.contains("none of its changes were saved"));
        assert_eq!(db.transaction_state().await.unwrap(), Some(false));
        assert_eq!(
            query(&mut *db, "SELECT count(*) FROM t").await.unwrap(),
            vec![vec![Value::Integer(0)]]
        );
    }
    let manual = QueryOptions {
        auto_commit: false,
        ..Default::default()
    };
    assert!(db.execute("SELECT * FROM missing", manual).await.is_err());
    assert_eq!(db.transaction_state().await.unwrap(), Some(false));
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn statements_that_need_care_return_typed_results() {
    let mut db = memory().await;
    assert_eq!(
        failure(&mut *db, "SELECT 1; SELECT 2").await.kind,
        ErrorKind::Unsupported
    );
    assert_eq!(
        failure(&mut *db, "-- only a note").await.kind,
        ErrorKind::InvalidInput
    );
    assert_eq!(
        failure(&mut *db, "SELECT ?").await.kind,
        ErrorKind::InvalidInput
    );
    assert_eq!(
        failure(&mut *db, "SELEC 1").await.vendor_code.as_deref(),
        Some("Parser")
    );
    script(
        &mut *db,
        &[
            "CREATE TABLE sales (city VARCHAR, year INTEGER, amount INTEGER)",
            "INSERT INTO sales VALUES ('Oslo', 2023, 5), ('Oslo', 2024, 7)",
        ],
    )
    .await;
    assert_eq!(
        query(&mut *db, "PIVOT sales ON year USING sum(amount)")
            .await
            .unwrap(),
        vec![vec![text("Oslo"), Value::Integer(5), Value::Integer(7)]]
    );
    assert_eq!(query(&mut *db, "FROM sales").await.unwrap().len(), 2);
    assert_eq!(query(&mut *db, "SUMMARIZE sales").await.unwrap().len(), 3);
    assert_eq!(query(&mut *db, "DESCRIBE sales").await.unwrap().len(), 3);
    assert_eq!(
        query(
            &mut *db,
            "INSERT INTO sales VALUES ('Rome', 2024, 1) RETURNING city"
        )
        .await
        .unwrap(),
        vec![vec![text("Rome")]]
    );
    let long = query(&mut *db, "SELECT repeat('界', 2000000)")
        .await
        .unwrap();
    assert!(matches!(
        long[0][0],
        Value::Deferred {
            byte_length: 6_000_000,
            ..
        }
    ));
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn sessions_share_a_file_and_release_it_when_they_close() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("shared.duckdb");
    let mut first = driver().connect(options(&path, false)).await.unwrap();
    script(&mut *first, &["CREATE TABLE t AS SELECT 7 AS id"]).await;
    let opener = first.sibling_sessions().unwrap();
    let mut sibling = opener.open().await.unwrap();
    assert_eq!(
        query(&mut *sibling, "SELECT id FROM t").await.unwrap(),
        vec![vec![Value::Integer(7)]]
    );
    let conflict = driver()
        .connect(options(&path, true))
        .await
        .err()
        .expect("one file cannot be open with two access modes");
    assert!(conflict.message.contains("different read-only setting"));
    let unread = first
        .execute("SELECT i FROM range(1000000) t(i)", QueryOptions::default())
        .await
        .unwrap();
    sibling.close().await.unwrap();
    first.close().await.unwrap();
    drop(unread);
    assert_eq!(
        opener.open().await.err().unwrap().kind,
        ErrorKind::Disconnected
    );
    let mut reader = driver().connect(options(&path, true)).await.unwrap();
    let error = failure(&mut *reader, "INSERT INTO t VALUES (8)").await;
    assert!(error.message.contains("read-only"), "{}", error.message);
    let databases = reader.list_databases().await.unwrap();
    assert_eq!(databases.choices.len(), 1);
    assert_eq!(databases.choices[0].label, "shared.duckdb");
    reader.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn memory_databases_are_separate_and_never_read_only() {
    let mut first = memory().await;
    let mut second = memory().await;
    script(&mut *first, &["CREATE TABLE only_here (id INTEGER)"]).await;
    assert!(query(&mut *second, "FROM only_here").await.is_err());
    let error = driver()
        .connect(options(std::path::Path::new(":memory:"), true))
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    first.close().await.unwrap();
    second.close().await.unwrap();
}

const SCHEMA: &[&str] = &[
    "CREATE SCHEMA shop",
    "CREATE TYPE shop.mood AS ENUM ('it''s sad', 'happy')",
    "CREATE TABLE shop.city (id INTEGER PRIMARY KEY, name VARCHAR UNIQUE)",
    "CREATE TABLE shop.person (id BIGINT PRIMARY KEY, name VARCHAR NOT NULL DEFAULT 'x', twice BIGINT GENERATED ALWAYS AS (id * 2), feeling shop.mood, ratio FLOAT, tags INTEGER[], city_id INTEGER REFERENCES shop.city(id), age INTEGER CHECK (age > 0), active BOOLEAN)",
    "COMMENT ON TABLE shop.person IS 'It''s people'",
    "COMMENT ON COLUMN shop.person.name IS 'Full name'",
    "CREATE UNIQUE INDEX person_name ON shop.person (name)",
    "CREATE VIEW shop.adults AS SELECT * FROM shop.person WHERE age > 17",
    "CREATE SEQUENCE shop.numbers START 5",
    "CREATE MACRO shop.add_one(a) AS a + 1",
    "CREATE MACRO shop.first_cities(n) AS TABLE SELECT * FROM shop.city LIMIT n",
];

async fn child(db: &mut dyn Connection, parent: &ObjectId, name: &str) -> SchemaObject {
    db.load_metadata(Some(parent.clone()))
        .await
        .unwrap()
        .into_iter()
        .find(|object| object.name == name)
        .unwrap_or_else(|| panic!("{name} is not in {}", parent.0))
}

async fn object(db: &mut dyn Connection, group: &str, name: &str) -> SchemaObject {
    let schemas = db.load_metadata(None).await.unwrap();
    let schema = schemas.iter().find(|object| object.name == "shop").unwrap();
    let group = child(db, &schema.id, group).await;
    child(db, &group.id, name).await
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn the_catalog_shows_each_object_and_its_ddl_runs_again() {
    let mut db = memory().await;
    script(&mut *db, SCHEMA).await;
    let schemas = db.load_metadata(None).await.unwrap();
    assert_eq!(schemas[0].name, "main");
    let mut ddl = Vec::new();
    for (group, name) in [
        ("Types", "mood"),
        ("Tables", "city"),
        ("Tables", "person"),
        ("Views", "adults"),
        ("Sequences", "numbers"),
        ("Macros", "add_one"),
        ("Macros", "first_cities"),
        ("Indexes", "person_name"),
    ] {
        let object = object(&mut *db, group, name).await;
        assert_eq!(object.qualified_name, format!("\"shop\".\"{name}\""));
        ddl.push((name, db.object_ddl(&object.id).await.unwrap()));
    }
    let person = object(&mut *db, "Tables", "person").await;
    let children = db.load_metadata(Some(person.id.clone())).await.unwrap();
    let of_kind = |kind: ObjectKind| children.iter().filter(move |child| child.kind == kind);
    assert_eq!(of_kind(ObjectKind::Column).count(), 9);
    for kind in [
        ObjectKind::PrimaryKey,
        ObjectKind::ForeignKey,
        ObjectKind::Index,
        ObjectKind::Other,
    ] {
        assert_eq!(of_kind(kind.clone()).count(), 1, "{kind:?}");
    }
    let key = of_kind(ObjectKind::ForeignKey).next().unwrap();
    assert!(
        db.object_ddl(&key.id)
            .await
            .unwrap()
            .contains("FOREIGN KEY (city_id) REFERENCES shop.city(id)")
    );
    db.close().await.unwrap();

    let mut copy = memory().await;
    script(&mut *copy, &["CREATE SCHEMA shop"]).await;
    for (name, text) in ddl.iter().filter(|(name, _)| *name != "person_name") {
        for statement in text.split_inclusive(";\n") {
            query(&mut *copy, statement)
                .await
                .unwrap_or_else(|error| panic!("{name}: {statement}: {}", error.message));
        }
    }
    let again = object(&mut *copy, "Tables", "person").await;
    assert_eq!(copy.object_ddl(&again.id).await.unwrap(), ddl[2].1);
    let page = copy.load_metadata_page(None, 0, 1).await.unwrap();
    assert_eq!((page.objects.len(), page.next_offset), (1, Some(1)));
    copy.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn the_diagram_links_tables_by_foreign_key() {
    let mut db = memory().await;
    script(&mut *db, SCHEMA).await;
    let person = object(&mut *db, "Tables", "person").await;
    let schemas = db.load_metadata(None).await.unwrap();
    let schema = schemas.iter().find(|object| object.name == "shop").unwrap();
    for id in [&person.id, &schema.id] {
        let graph = db.load_object_graph(id).await.unwrap();
        assert_eq!(graph.tables.len(), 2);
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].source_columns, ["city_id"]);
        assert_eq!(graph.edges[0].target_columns, ["id"]);
        assert!(
            graph
                .tables
                .iter()
                .all(|table| table.columns[0].primary_key)
        );
    }
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_grid_edit_changes_one_row_or_reports_the_conflict() {
    let mut db = memory().await;
    script(&mut *db, SCHEMA).await;
    script(
        &mut *db,
        &[
            "INSERT INTO shop.city VALUES (1, 'Oslo')",
            "INSERT INTO shop.person (id, name, feeling, ratio, tags, city_id, age, active) VALUES (1, 'Ada', 'happy', 0.1, [1, 2], 1, 36, true)",
        ],
    )
    .await;
    let sql = "SELECT * FROM shop.person";
    let mut cursor = db.execute(sql, QueryOptions::default()).await.unwrap();
    let names: Vec<String> = cursor.columns().iter().map(|c| c.name.clone()).collect();
    let row = drain(&mut *cursor).await.unwrap().remove(0);
    let target = db.inspect_edit_query(sql, names.clone()).await.unwrap();
    assert_eq!(target.reason, "");
    assert_eq!(target.target.key_columns, ["id"]);
    let cells = db.inspect_result_cells(None, sql, names).await.unwrap();
    assert_eq!(cells[3].enum_choices, ["it's sad", "happy"]);
    assert_eq!(cells[6].fk_target_column, "id");
    assert!(cells[8].boolean);
    let columns: Vec<GridEditColumn> = target
        .aligned_columns()
        .into_iter()
        .map(|column| GridEditColumn {
            result_name: column.name.clone(),
            name: column.name,
            database_type: column.database_type,
            key: column.key,
            generated: column.generated,
            enum_source_column: String::new(),
            enum_choices: Vec::new(),
        })
        .collect();
    let mut current = row.clone();
    current[3] = text("it's sad");
    current[4] = Value::Real(0.25);
    current[5] = text("[3]");
    let mut touched = vec![false; row.len()];
    touched[3..6].fill(true);
    let request = GridEditRequest {
        driver: GridEditDriver::Duckdb,
        qualified_name: target.target.qualified_name.clone(),
        parameter_style: target.target.parameter_style.clone(),
        reason: String::new(),
        object_read_only: false,
        columns,
        rows: vec![GridEditRow {
            current,
            original: row,
            touched,
            expressions: Vec::new(),
            inserted: false,
            deleted: false,
        }],
    };
    let batch = || EditBatch {
        statements: plan_grid_edits(&request)
            .unwrap()
            .statements
            .into_iter()
            .map(|planned| planned.statement)
            .collect(),
    };
    let summary = db.apply_edit_batch(batch()).await.unwrap();
    assert_eq!(summary.affected_rows, [1]);
    assert_eq!(
        query(
            &mut *db,
            "SELECT feeling::VARCHAR, ratio, tags FROM shop.person"
        )
        .await
        .unwrap(),
        vec![vec![text("it's sad"), Value::Real(0.25), text("[3]")]]
    );
    let conflict = db.apply_edit_batch(batch()).await.unwrap_err();
    assert!(conflict.message.starts_with("Edit conflict"));
    assert_eq!(conflict.failed_statement, Some(0));
    assert_eq!(db.transaction_state().await.unwrap(), Some(false));
    let view = object(&mut *db, "Views", "adults").await;
    assert_eq!(
        db.inspect_edit_target(&view.id).await.unwrap().reason,
        "Only base tables can be edited"
    );
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn object_data_pages_through_a_table() {
    let mut db = memory().await;
    script(
        &mut *db,
        &[
            "CREATE SCHEMA shop",
            "CREATE TABLE shop.numbers AS SELECT i AS id, [i] AS list FROM range(2500) t(i)",
        ],
    )
    .await;
    let table = object(&mut *db, "Tables", "numbers").await;
    let mut cursor = db
        .open_object(
            &table.id,
            &ObjectDataTime::Current,
            DEFAULT_RESULT_MEMORY_BUDGET,
        )
        .await
        .unwrap();
    assert_eq!(cursor.columns()[1].database_type, "BIGINT[]");
    let rows = drain(&mut *cursor).await.unwrap();
    assert_eq!(rows.len(), 2500);
    for (row, expected) in rows.iter().zip(0..) {
        assert_eq!(row[0], Value::Integer(expected));
    }
    script(
        &mut *db,
        &["ALTER TABLE shop.numbers ADD COLUMN extra INTEGER"],
    )
    .await;
    let mut cursor = db
        .open_object(
            &table.id,
            &ObjectDataTime::Current,
            DEFAULT_RESULT_MEMORY_BUDGET,
        )
        .await
        .unwrap();
    cursor
        .fetch_page(PageSize::new(100).unwrap())
        .await
        .unwrap();
    script(&mut *db, &["ALTER TABLE shop.numbers DROP COLUMN extra"]).await;
    let error = cursor.fetch_page(PageSize::default()).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::StaleHandle);
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn nested_text_casts_back_to_the_same_value() {
    let mut db = memory().await;
    for expression in [
        "{'a': 'it''s', 'b': 'x y', 'c': ' z', 'd': '', 'e': 'NULL', 'f': NULL, 'g': 'a,b', 'h': 'q\"q', 'i': 'b\\s', 'j': 'p=q'}",
        "map{'a b': 1, 'c,d': 2, '': 3}",
        "[1.5, 'nan'::DOUBLE, 1e20, 1e-7, 100, '-infinity'::DOUBLE]",
        "[0.1::FLOAT, 3.4e38::FLOAT]",
        "[TIMESTAMP '2020-01-01 01:02:03.25', 'infinity'::TIMESTAMP, '0044-03-15 (BC) 00:00:00'::TIMESTAMP]",
        "['2020-01-01 01:02:03+03'::TIMESTAMPTZ]",
        "[INTERVAL '14 months -3 days 04:05:06.5']",
        "['\\x00\\xFFa'::BLOB]",
        "[['x', NULL], [], NULL]",
        "[true, false]",
        "{'p': {'q': [1.25, 2.50]}}",
    ] {
        let rows = query(
            &mut *db,
            &format!("SELECT v, typeof(v) FROM (SELECT {expression} AS v)"),
        )
        .await
        .unwrap();
        let [Value::Text(shown), Value::Text(database_type)] = rows[0].as_slice() else {
            panic!("{expression} is not text");
        };
        let shown = shown.replace('\'', "''");
        assert_eq!(
            query(
                &mut *db,
                &format!(
                    "SELECT ({expression}) IS NOT DISTINCT FROM CAST('{shown}' AS {database_type})"
                )
            )
            .await
            .unwrap_or_else(|error| panic!("{shown}: {}", error.message)),
            vec![vec![Value::Bool(true)]],
            "{shown}"
        );
    }
    db.close().await.unwrap();
}

const HELD_FILE: &str = "CHOSCORDB_TEST_DUCKDB_HELD_FILE";

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn holds_a_file_for_another_test() {
    let Some(path) = std::env::var_os(HELD_FILE) else {
        return;
    };
    let mut db = driver()
        .connect(options(path.as_ref(), false))
        .await
        .unwrap();
    println!("held");
    std::io::stdin().read_line(&mut String::new()).unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the DuckDB engine"]
async fn a_file_that_another_program_uses_is_a_clear_error() {
    use std::io::{BufRead, Write};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("held.duckdb");
    let mut holder = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "--nocapture",
            "holds_a_file_for_another_test",
        ])
        .env(HELD_FILE, &path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = std::io::BufReader::new(holder.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("held")));
    for read_only in [false, true] {
        let error = driver()
            .connect(options(&path, read_only))
            .await
            .err()
            .unwrap();
        assert_eq!(error.kind, ErrorKind::Connection);
        assert!(
            error.message.contains("has this DuckDB file open"),
            "{}",
            error.message
        );
    }
    holder.stdin.take().unwrap().write_all(b"\n").unwrap();
    assert!(holder.wait().unwrap().success());
    let mut db = driver().connect(options(&path, false)).await.unwrap();
    db.close().await.unwrap();
}
