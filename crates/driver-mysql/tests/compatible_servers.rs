use choscordb_driver_api::*;
use choscordb_driver_mysql::MysqlDriver;

async fn connect() -> Box<dyn Connection> {
    let port = std::env::var("CHOSCORDB_TEST_TIDB_PORT")
        .expect("CHOSCORDB_TEST_TIDB_PORT must name a disposable server")
        .parse()
        .unwrap();
    MysqlDriver
        .connect(ConnectionOptions::Mysql {
            proxy: None,
            proxy_secret: None,
            host: "127.0.0.1".into(),
            port,
            database: "test".into(),
            user: "root".into(),
            password: None,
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
        .unwrap()
}

#[tokio::test]
#[ignore = "requires disposable TiDB server"]
async fn tidb_tables_browse_edit_and_describe() {
    let mut connection = connect().await;
    for sql in [
        "DROP TABLE IF EXISTS compatible_child",
        "DROP TABLE IF EXISTS compatible_parent",
        "CREATE TABLE compatible_parent (id BIGINT PRIMARY KEY, name VARCHAR(40) NOT NULL)",
        "CREATE TABLE compatible_child (id BIGINT PRIMARY KEY, parent_id BIGINT, FOREIGN KEY (parent_id) REFERENCES compatible_parent(id))",
        "INSERT INTO compatible_parent VALUES (1, 'first')",
    ] {
        connection
            .execute(sql, QueryOptions::default())
            .await
            .unwrap();
    }
    connection.commit().await.unwrap();
    let parent = ObjectId(r#"["test","compatible_parent"]"#.into());

    let ddl = connection.object_ddl(&parent).await.unwrap();
    assert!(ddl.contains("compatible_parent"), "{ddl}");
    let graph = connection.load_object_graph(&parent).await.unwrap();
    assert_eq!((graph.tables.len(), graph.edges.len()), (2, 1));

    let target = connection.inspect_edit_target(&parent).await.unwrap();
    assert_eq!(target.key_columns, ["id"]);
    let update = |id| EditStatement {
        sql: "UPDATE compatible_parent SET name=? WHERE id=?".into(),
        params: vec![Value::Text("second".into()), Value::Integer(id)],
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
    assert_eq!(table_rows(&mut *connection, &parent).await, "first");
    connection
        .apply_edit_batch(EditBatch {
            statements: vec![update(1)],
        })
        .await
        .unwrap();
    assert_eq!(table_rows(&mut *connection, &parent).await, "second");
}

async fn table_rows(connection: &mut dyn Connection, table: &ObjectId) -> String {
    let mut data = connection
        .open_object(table, &ObjectDataTime::Current, 4 << 20)
        .await
        .unwrap();
    let page = data.fetch_page(PageSize::new(100).unwrap()).await.unwrap();
    data.close().await.unwrap();
    let [row] = &page.rows[..] else {
        panic!("expected one row")
    };
    let Value::Text(name) = &row[1] else {
        panic!("expected text")
    };
    name.clone()
}

#[tokio::test]
#[ignore = "requires disposable TiDB server"]
async fn tidb_refuses_a_read_only_session_that_it_cannot_enforce() {
    assert_eq!(connect().await.read_only_session_sql(), None);
}
