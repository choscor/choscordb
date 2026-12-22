use choscordb_driver_api::*;
use choscordb_driver_postgres::PostgresDriver;

async fn connect(variable: &str) -> Box<dyn Connection> {
    let config: tokio_postgres::Config = std::env::var(variable)
        .unwrap_or_else(|_| panic!("{variable} must name a disposable server"))
        .parse()
        .unwrap();
    PostgresDriver
        .connect(ConnectionOptions::Postgres {
            ssh_jump_secrets: Default::default(),
            ssh_private_key: None,
            ssh_jump_private_keys: Default::default(),
            proxy: None,
            proxy_secret: None,
            host: "127.0.0.1".into(),
            port: config.get_ports()[0],
            database: config.get_dbname().unwrap().into(),
            user: config.get_user().unwrap().into(),
            password: config
                .get_password()
                .map(|value| Secret::new(std::str::from_utf8(value).unwrap())),
            ssh_secret: None,
            tls: TlsMode::Disable,
            ssh: None,
            tls_identity: None,
            root_certificate: None,
        })
        .await
        .unwrap()
}

async fn run(connection: &mut dyn Connection, sql: &str) -> Result<Vec<Row>> {
    let options = QueryOptions {
        auto_commit: true,
        ..Default::default()
    };
    let mut cursor = connection.execute(sql, options).await?;
    let mut rows = vec![];
    loop {
        let page = cursor.fetch_page(PageSize::new(100)?).await?;
        rows.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    assert!(cursor.columns().is_empty() || cursor.summary().affected_rows.is_none());
    cursor.close().await?;
    Ok(rows)
}

async fn relation(connection: &mut dyn Connection, name: &str) -> ObjectId {
    let rows = run(connection, &format!("SELECT '{name}'::regclass::oid::int8"))
        .await
        .unwrap();
    let Value::Integer(oid) = rows[0][0] else {
        panic!("expected relation oid")
    };
    ObjectId(format!("pg:relation:{oid}"))
}

async fn browse_edit_and_describe(variable: &str) {
    let mut connection = connect(variable).await;
    let connection = &mut *connection;
    for sql in [
        "DROP VIEW IF EXISTS compatible_view",
        "DROP TABLE IF EXISTS compatible_child",
        "DROP TABLE IF EXISTS compatible_parent",
        "CREATE TABLE compatible_parent (id INT8 PRIMARY KEY, name TEXT NOT NULL)",
        "CREATE TABLE compatible_child (id INT8 PRIMARY KEY, parent_id INT8 REFERENCES compatible_parent(id))",
        "CREATE VIEW compatible_view AS SELECT id, name FROM compatible_parent",
        "INSERT INTO compatible_parent VALUES (1, 'first')",
    ] {
        if let Err(error) = run(connection, sql).await {
            panic!("{sql}: {}", error.message)
        }
    }
    let parent = relation(connection, "compatible_parent").await;

    let ddl = connection.object_ddl(&parent).await.unwrap();
    assert!(
        ddl.contains("CREATE TABLE") && ddl.contains("compatible_parent"),
        "{ddl}"
    );
    let view = relation(connection, "compatible_view").await;
    let ddl = connection.object_ddl(&view).await.unwrap();
    assert!(
        ddl.contains("VIEW") && ddl.contains("compatible_view"),
        "{ddl}"
    );

    let graph = connection.load_object_graph(&parent).await.unwrap();
    assert_eq!((graph.tables.len(), graph.edges.len()), (2, 1));
    let schema = run(connection, "SELECT 'public'::regnamespace::oid::int8")
        .await
        .unwrap();
    let Value::Integer(schema) = schema[0][0] else {
        panic!("expected schema oid")
    };
    let graph = connection
        .load_object_graph(&ObjectId(format!("pg:schema:{schema}")))
        .await
        .unwrap();
    assert!(
        graph
            .tables
            .iter()
            .any(|table| table.qualified_name.contains("compatible_child"))
    );

    let mut data = connection
        .open_object(&parent, &ObjectDataTime::Current, 4 << 20)
        .await
        .unwrap();
    let page = data.fetch_page(PageSize::new(100).unwrap()).await.unwrap();
    data.close().await.unwrap();
    assert_eq!(
        page.rows,
        [[Value::Integer(1), Value::Text("first".into())]]
    );

    let target = connection.inspect_edit_target(&parent).await.unwrap();
    assert_eq!(target.key_columns, ["id"]);
    let update = |expected| EditStatement {
        sql: "UPDATE compatible_parent SET name=$1 WHERE id=$2".into(),
        params: vec![Value::Text("second".into()), Value::Integer(expected)],
        expected_rows: Some(1),
    };
    assert!(
        connection
            .apply_edit_batch(EditBatch {
                statements: vec![update(1), update(404)],
            })
            .await
            .is_err()
    );
    let name = "SELECT name FROM compatible_parent";
    assert_eq!(
        run(connection, name).await.unwrap(),
        [[Value::Text("first".into())]]
    );
    connection
        .apply_edit_batch(EditBatch {
            statements: vec![update(1)],
        })
        .await
        .unwrap();
    assert_eq!(
        run(connection, name).await.unwrap(),
        [[Value::Text("second".into())]]
    );

    let lock = connection.read_only_session_sql().unwrap();
    run(connection, lock).await.unwrap();
    assert!(
        run(connection, "DELETE FROM compatible_parent")
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "requires disposable CockroachDB server"]
async fn cockroachdb_tables_browse_edit_and_describe() {
    browse_edit_and_describe("CHOSCORDB_TEST_COCKROACHDB").await;
}

#[tokio::test]
#[ignore = "requires disposable YugabyteDB server"]
async fn yugabytedb_tables_browse_edit_and_describe() {
    browse_edit_and_describe("CHOSCORDB_TEST_YUGABYTEDB").await;
}

#[tokio::test]
#[ignore = "requires disposable CockroachDB server"]
async fn cockroachdb_inspects_a_query_while_its_result_is_open() {
    let mut connection = connect("CHOSCORDB_TEST_COCKROACHDB").await;
    let connection = &mut *connection;
    for sql in [
        "DROP TABLE IF EXISTS open_result",
        "CREATE TABLE open_result (id INT8 PRIMARY KEY)",
        "INSERT INTO open_result SELECT generate_series(1, 20000)",
    ] {
        run(connection, sql).await.unwrap();
    }
    for (sql, rows, editable) in [
        ("SELECT * FROM open_result WHERE id <= 300", 300, true),
        ("SELECT * FROM open_result", 20_000, false),
    ] {
        let mut result = connection
            .execute_bounded(sql, QueryOptions::default(), 1024 * 1024)
            .await
            .unwrap();
        let inspected = connection.inspect_edit_query(sql, vec!["id".into()]).await;
        match inspected {
            Ok(query) => assert!(editable && !query.target.qualified_name.is_empty()),
            Err(error) => assert!(!editable && error.kind == ErrorKind::Unsupported, "{error}"),
        }
        let mut received = 0;
        loop {
            let page = result
                .fetch_page_bounded(PageSize::new(1000).unwrap(), 1024 * 1024)
                .await
                .unwrap();
            received += page.rows.len();
            if !page.has_more {
                break;
            }
        }
        assert_eq!(received, rows);
        result.close().await.unwrap();
    }
    run(connection, "DROP TABLE open_result").await.unwrap();
}
