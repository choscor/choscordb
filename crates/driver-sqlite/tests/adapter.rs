use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
async fn connect() -> Box<dyn Connection> {
    SqliteDriver
        .connect(ConnectionOptions::Sqlite {
            path: ":memory:".into(),
            read_only: false,
        })
        .await
        .unwrap()
}
#[tokio::test]
async fn result_cell_catalog_links_only_verified_single_column_keys_without_edit_permission() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE parent(id INTEGER PRIMARY KEY, code TEXT UNIQUE)",
        false,
    )
    .await;
    run(&mut c, "CREATE TABLE child(parent_id INTEGER REFERENCES parent(id), a TEXT, b TEXT, FOREIGN KEY(a,b) REFERENCES parent(id,code))", false).await;
    let metadata = c
        .inspect_result_cells(
            None,
            "SELECT parent_id, a, b FROM child",
            vec!["parent_id".into(), "a".into(), "b".into()],
        )
        .await
        .unwrap();
    assert_eq!(metadata[0].source_column, "parent_id");
    assert_eq!(metadata[0].fk_target_column, "id");
    assert_eq!(metadata[0].fk_target_object, "[\"main\",\"parent\"]");
    assert!(metadata[1].fk_target_object.is_empty());
    assert!(metadata[2].fk_target_object.is_empty());
    let expression = c
        .inspect_result_cells(
            None,
            "SELECT parent_id + 1 AS parent_id FROM child",
            vec!["parent_id".into()],
        )
        .await
        .unwrap();
    assert!(expression[0].fk_target_object.is_empty());
    let duplicate = c
        .inspect_result_cells(
            None,
            "SELECT parent_id AS x, parent_id AS y FROM child",
            vec!["x".into(), "y".into()],
        )
        .await
        .unwrap();
    assert!(
        duplicate
            .iter()
            .all(|column| column.fk_target_object.is_empty())
    );
    run(&mut c, "CREATE TABLE ambiguous(a INTEGER REFERENCES parent(id), b TEXT, FOREIGN KEY(a,b) REFERENCES parent(id,code))", false).await;
    let ambiguous = c
        .inspect_result_cells(None, "SELECT a FROM ambiguous", vec!["a".into()])
        .await
        .unwrap();
    assert!(ambiguous[0].fk_target_object.is_empty());
    let object = c
        .inspect_result_cells(
            Some(&ObjectId("[\"main\",\"child\"]".into())),
            "",
            vec!["parent_id".into()],
        )
        .await
        .unwrap();
    assert_eq!(object[0].fk_target_column, "id");
}
#[tokio::test]
async fn result_cell_catalog_resolves_implicit_single_primary_key_target() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE parent(id INTEGER PRIMARY KEY)", false).await;
    run(
        &mut c,
        "CREATE TABLE child(parent_id INTEGER REFERENCES parent)",
        false,
    )
    .await;
    let metadata = c
        .inspect_result_cells(
            None,
            "SELECT parent_id FROM child",
            vec!["parent_id".into()],
        )
        .await
        .unwrap();
    assert_eq!(metadata[0].fk_target_column, "id");
}
#[tokio::test]
async fn reviewed_batch_binds_values_and_rolls_back_on_conflict() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE items(id INTEGER PRIMARY KEY, name TEXT)",
        false,
    )
    .await;
    run(&mut c, "INSERT INTO items VALUES(1, 'old')", false).await;
    let insert = EditStatement {
        sql: "INSERT INTO items(name) VALUES(?)".into(),
        params: vec![Value::Text("a'b".into())],
        expected_rows: None,
    };
    let stale = EditStatement {
        sql: "UPDATE items SET name=? WHERE id=? AND name=?".into(),
        params: vec![
            Value::Text("new".into()),
            Value::Integer(1),
            Value::Text("stale".into()),
        ],
        expected_rows: Some(1),
    };
    assert!(
        c.apply_edit_batch(EditBatch {
            statements: vec![insert.clone(), stale],
        })
        .await
        .is_err()
    );
    let mut result = c
        .execute("SELECT count(*) FROM items", QueryOptions::default())
        .await
        .unwrap();
    assert_eq!(
        result.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(1)
    );
    result.close().await.unwrap();
    assert_eq!(
        c.apply_edit_batch(EditBatch {
            statements: vec![insert],
        })
        .await
        .unwrap()
        .affected_rows,
        vec![1]
    );
    let mut result = c
        .execute("SELECT name FROM items WHERE id=2", QueryOptions::default())
        .await
        .unwrap();
    assert_eq!(
        result.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Text("a'b".into())
    );
}
#[tokio::test]
async fn edit_target_uses_catalog_key_and_quotes_table_name() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE \"order\"(id INTEGER PRIMARY KEY, name TEXT)",
        false,
    )
    .await;
    let target = c
        .inspect_edit_target(&ObjectId("[\"main\",\"order\"]".into()))
        .await
        .unwrap();
    assert_eq!(target.qualified_name, "\"main\".\"order\"");
    assert_eq!(target.key_columns, vec!["id"]);
    assert!(
        target
            .columns
            .iter()
            .find(|column| column.name == "id")
            .unwrap()
            .key
    );
    run(&mut c, "CREATE TABLE keyless(name TEXT)", false).await;
    let target = c
        .inspect_edit_target(&ObjectId("[\"main\",\"keyless\"]".into()))
        .await
        .unwrap();
    assert!(target.key_columns.is_empty());
    assert!(target.reason.contains("inserts only"));
    run(
        &mut c,
        "CREATE TABLE unique_key(code TEXT NOT NULL UNIQUE, value TEXT)",
        false,
    )
    .await;
    let target = c
        .inspect_edit_target(&ObjectId("[\"main\",\"unique_key\"]".into()))
        .await
        .unwrap();
    assert_eq!(target.key_columns, vec!["code"]);
    run(
        &mut c,
        "CREATE TABLE nullable_pk(code TEXT PRIMARY KEY, value TEXT)",
        false,
    )
    .await;
    let target = c
        .inspect_edit_target(&ObjectId("[\"main\",\"nullable_pk\"]".into()))
        .await
        .unwrap();
    assert!(target.key_columns.is_empty());
}
#[tokio::test]
async fn editable_query_requires_direct_unique_key_mapping() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT)",
        false,
    )
    .await;
    let eligible = c
        .inspect_edit_query(
            "SELECT id AS person_id, upper(name) AS label, name FROM people WHERE id=1",
            vec!["person_id".into(), "label".into(), "name".into()],
        )
        .await
        .unwrap();
    assert!(eligible.reason.is_empty(), "{}", eligible.reason);
    assert_eq!(eligible.source_columns, vec!["id", "", "name"]);
    assert_eq!(eligible.target.key_columns, vec!["id"]);
    let implicit_alias = c
        .inspect_edit_query(
            "SELECT id person_id, name FROM people",
            vec!["person_id".into(), "name".into()],
        )
        .await
        .unwrap();
    assert!(
        implicit_alias.reason.is_empty(),
        "{}",
        implicit_alias.reason
    );
    assert_eq!(implicit_alias.source_columns, vec!["id", "name"]);
    let missing = c
        .inspect_edit_query("SELECT name FROM people", vec!["name".into()])
        .await
        .unwrap();
    assert!(!missing.reason.is_empty());
    let joined = c
        .inspect_edit_query(
            "SELECT people.id FROM people JOIN other ON true",
            vec!["id".into()],
        )
        .await
        .unwrap();
    assert!(!joined.reason.is_empty());
}
#[tokio::test]
async fn query_eligibility_inspection_preserves_active_paging_cursor() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT)",
        false,
    )
    .await;
    run(&mut c, "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<250) INSERT INTO people SELECT x,printf('person-%d',x) FROM n", false).await;
    let mut result = c
        .execute(
            "SELECT id,name FROM people ORDER BY id",
            QueryOptions::default(),
        )
        .await
        .unwrap();
    let first = result
        .fetch_page(PageSize::new(100).unwrap())
        .await
        .unwrap();
    assert_eq!(first.rows[0][0], Value::Integer(1));
    assert!(first.has_more);
    let query = c
        .inspect_edit_query(
            "SELECT id,name FROM people ORDER BY id",
            vec!["id".into(), "name".into()],
        )
        .await
        .unwrap();
    assert!(query.reason.is_empty());
    let presentation = c
        .inspect_result_cells(
            None,
            "SELECT id,name FROM people ORDER BY id",
            vec!["id".into(), "name".into()],
        )
        .await
        .unwrap();
    assert_eq!(presentation[0].source_column, "id");
    let second = result
        .fetch_page(PageSize::new(100).unwrap())
        .await
        .unwrap();
    assert_eq!(second.rows[0][0], Value::Integer(101));
    assert!(second.has_more);
}
#[tokio::test]
async fn reviewed_batch_refuses_manual_transaction_and_rolls_back_constraint_failure() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE t(id INTEGER PRIMARY KEY, value TEXT UNIQUE)",
        false,
    )
    .await;
    run(&mut c, "BEGIN", false).await;
    let insert = EditStatement {
        sql: "INSERT INTO t(id,value) VALUES(?,?)".into(),
        params: vec![Value::Integer(1), Value::Text("one".into())],
        expected_rows: None,
    };
    assert_eq!(
        c.apply_edit_batch(EditBatch {
            statements: vec![insert.clone()],
        })
        .await
        .unwrap_err()
        .kind,
        ErrorKind::InvalidInput
    );
    c.rollback().await.unwrap();
    let duplicate = EditStatement {
        sql: "INSERT INTO t(id,value) VALUES(?,?)".into(),
        params: vec![Value::Integer(2), Value::Text("one".into())],
        expected_rows: None,
    };
    assert!(
        c.apply_edit_batch(EditBatch {
            statements: vec![insert, duplicate],
        })
        .await
        .is_err()
    );
    let mut result = c
        .execute("SELECT count(*) FROM t", QueryOptions::default())
        .await
        .unwrap();
    assert_eq!(
        result.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(0)
    );
}
#[tokio::test]
async fn invalid_sqlite_file_fails_during_connect() {
    let path = std::env::temp_dir().join(format!("choscordb-invalid-{}.db", std::process::id()));
    std::fs::write(&path, b"this is not a sqlite database").unwrap();
    let result = SqliteDriver
        .connect(ConnectionOptions::Sqlite {
            path: path.clone(),
            read_only: true,
        })
        .await;
    std::fs::remove_file(path).unwrap();
    assert!(
        result.is_err(),
        "invalid database must fail before Connected"
    );
}
#[tokio::test]
async fn real_sqlite_preserves_null_empty_and_pages() {
    let mut c = connect().await;
    let mut r = c
        .execute("SELECT NULL, '', 42, x'00ff'", QueryOptions::default())
        .await
        .unwrap();
    let page = r.fetch_page(PageSize::default()).await.unwrap();
    assert_eq!(
        page.rows,
        vec![vec![
            Value::Null,
            Value::Text("".into()),
            Value::Integer(42),
            Value::Binary(vec![0, 255])
        ]]
    );
    assert!(!page.has_more);
}
async fn run(c: &mut Box<dyn Connection>, sql: &str, manual: bool) {
    let mut r = c
        .execute(
            sql,
            QueryOptions {
                auto_commit: !manual,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    r.close().await.unwrap();
}
#[tokio::test]
async fn million_rows_stream_progressively() {
    let mut c = connect().await;
    let mut r=c.execute("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000) SELECT x FROM n",QueryOptions::default()).await.unwrap();
    for i in 0..1000 {
        let p = r.fetch_page(PageSize::default()).await.unwrap();
        assert_eq!(p.index, i);
        assert_eq!(p.rows.len(), 1000);
        assert_eq!(p.rows[0][0], Value::Integer((i * 1000 + 1) as i64));
        assert_eq!(p.has_more, i < 999);
        assert!(p.estimated_bytes() < 200_000);
    }
}
#[tokio::test]
async fn commit_and_rollback_have_real_effects() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE t(x)", false).await;
    run(&mut c, "INSERT INTO t VALUES(1)", true).await;
    c.rollback().await.unwrap();
    run(&mut c, "INSERT INTO t VALUES(2)", true).await;
    c.commit().await.unwrap();
    let mut r = c
        .execute("SELECT x FROM t", Default::default())
        .await
        .unwrap();
    assert_eq!(
        r.fetch_page(PageSize::default()).await.unwrap().rows,
        vec![vec![Value::Integer(2)]]
    );
}
#[tokio::test]
async fn native_cancel_interrupts_active_work_and_connection_recovers() {
    let mut c = connect().await;
    let cancel = c.cancellation_handle();
    let mut r=c.execute("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<100000000) SELECT sum(x) FROM n",Default::default()).await.unwrap();
    let (page, ()) = tokio::join!(r.fetch_page(PageSize::default()), async {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        cancel.cancel().await.unwrap();
    });
    assert_eq!(page.unwrap_err().kind, ErrorKind::Cancelled);
    r.close().await.unwrap();
    let mut r = c.execute("SELECT 1", Default::default()).await.unwrap();
    assert_eq!(
        r.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(1)
    );
}
#[tokio::test]
async fn timeout_is_distinguished_from_cancel() {
    let mut c = connect().await;
    let mut r=c.execute("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<100000000) SELECT sum(x) FROM n",QueryOptions{timeout:Some(std::time::Duration::from_millis(5)),..Default::default()}).await.unwrap();
    assert_eq!(
        r.fetch_page(PageSize::default()).await.unwrap_err().kind,
        ErrorKind::Timeout
    );
}
#[tokio::test]
async fn metadata_handles_adversarial_identifiers_and_loads_lazily() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE \"x'; DROP TABLE users;--\" (\"a\" INTEGER PRIMARY KEY, \"b\" TEXT UNIQUE)",
        false,
    )
    .await;
    let roots = c.load_metadata(None).await.unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].kind, ObjectKind::Database);
    let groups = c.load_metadata(Some(roots[0].id.clone())).await.unwrap();
    assert_eq!(
        groups.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
        vec!["Tables", "Views", "Indexes"]
    );
    let tables = c.load_metadata(Some(groups[0].id.clone())).await.unwrap();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].name, "x'; DROP TABLE users;--");
    let children = c.load_metadata(Some(tables[0].id.clone())).await.unwrap();
    assert!(children.iter().any(|c| c.kind == ObjectKind::PrimaryKey));
    assert!(children.iter().any(|c| c.kind == ObjectKind::UniqueKey));
    assert!(
        c.object_ddl(&tables[0].id)
            .await
            .unwrap()
            .contains("CREATE TABLE")
    );
}
#[tokio::test]
async fn schema_indexes_share_identity_with_table_indexes_and_expose_ddl() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE thing (value TEXT)", false).await;
    run(&mut c, "CREATE INDEX lookup ON thing(value)", false).await;
    let database = c.load_metadata(None).await.unwrap().remove(0);
    let groups = c.load_metadata(Some(database.id)).await.unwrap();
    let indexes = c
        .load_metadata(Some(
            groups
                .iter()
                .find(|g| g.name == "Indexes")
                .unwrap()
                .id
                .clone(),
        ))
        .await
        .unwrap();
    let index = indexes.iter().find(|i| i.name == "lookup").unwrap();
    assert_eq!(index.kind, ObjectKind::Index);
    assert_eq!(index.qualified_name, "\"main\".\"lookup\"");
    let tables = c
        .load_metadata(Some(
            groups
                .iter()
                .find(|g| g.name == "Tables")
                .unwrap()
                .id
                .clone(),
        ))
        .await
        .unwrap();
    let table_index = c
        .load_metadata(Some(tables[0].id.clone()))
        .await
        .unwrap()
        .into_iter()
        .find(|i| i.name == "lookup")
        .unwrap();
    assert_eq!(index.id, table_index.id);
    assert!(
        c.object_ddl(&index.id)
            .await
            .unwrap()
            .contains("CREATE INDEX lookup")
    );
}
#[tokio::test]
async fn large_blob_is_deferred_and_loaded_on_request() {
    let mut c = connect().await;
    let mut r = c
        .execute("SELECT zeroblob(1000000)", Default::default())
        .await
        .unwrap();
    let page = r.fetch_page(PageSize::default()).await.unwrap();
    assert!(page.estimated_bytes() < 1000);
    let Value::Deferred {
        handle,
        byte_length,
        ..
    } = page.rows[0][0]
    else {
        panic!("must defer blob")
    };
    assert_eq!(byte_length, 1000000);
    assert_eq!(
        r.load_value(handle).await.unwrap(),
        Value::Binary(vec![0; 1000000])
    );
}
#[tokio::test]
async fn stale_cancel_cannot_interrupt_a_subsequent_query() {
    let mut c = connect().await;
    let old = c.cancellation_handle();
    let mut first = c.execute("SELECT 1", Default::default()).await.unwrap();
    first.close().await.unwrap();
    let mut second = c.execute("SELECT 2", Default::default()).await.unwrap();
    old.cancel().await.unwrap();
    assert_eq!(
        second.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(2)
    );
}

#[tokio::test]
async fn sqlite_errors_preserve_vendor_codes_without_log_leaks() {
    let mut c = connect().await;
    let error = match c
        .execute(
            "SELECT secret_column FROM no_such_table",
            Default::default(),
        )
        .await
    {
        Ok(_) => panic!("expected missing table"),
        Err(e) => e,
    };
    assert!(error.vendor_code.is_some());
    assert!(!format!("{error:?}").contains("no_such_table"));
}

#[tokio::test]
async fn additional_statements_are_rejected_without_side_effects() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE t(x)", false).await;
    for sql in [
        "INSERT INTO t VALUES(1); INSERT INTO t VALUES(2)",
        "SELECT ';'; SELECT 2",
    ] {
        let e = match c.execute(sql, Default::default()).await {
            Ok(_) => panic!("multiple statements accepted"),
            Err(e) => e,
        };
        assert_eq!(e.kind, ErrorKind::Unsupported);
    }
    let mut r = c
        .execute(
            "SELECT count(*) FROM t; -- trailing comment\n",
            Default::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        r.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(0)
    );
}
#[tokio::test]
async fn timed_write_reports_timeout_and_rolls_back_statement() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE t(x)", false).await;
    let e=match c.execute("INSERT INTO t WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<100000000) SELECT x FROM n",QueryOptions{timeout:Some(std::time::Duration::from_millis(5)),..Default::default()}).await {Ok(_)=>panic!("write should time out"),Err(e)=>e};
    assert_eq!(e.kind, ErrorKind::Timeout);
    let mut r = c
        .execute("SELECT count(*) FROM t", Default::default())
        .await
        .unwrap();
    assert_eq!(
        r.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(0)
    );
}

#[tokio::test]
async fn dropping_connection_interrupts_retained_cursor_worker() {
    let mut c = connect().await;
    let mut cursor=c.execute("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<100000000) SELECT sum(x) FROM n",Default::default()).await.unwrap();
    let work = async {
        tokio::join!(cursor.fetch_page(PageSize::default()), async {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            drop(c);
        })
    };
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(1), work)
        .await
        .expect("worker must settle after connection drop");
    assert!(result.is_err());
    assert!(cursor.fetch_page(PageSize::default()).await.is_err());
}

#[tokio::test]
async fn cancellation_before_worker_starts_is_remembered_and_does_not_write() {
    let mut c = connect().await;
    let previous = c.cancellation_handle();
    run(&mut c, "CREATE TABLE t(value INTEGER)", true).await;
    let pending = c.cancellation_handle();
    pending.cancel().await.unwrap();
    previous.cancel().await.unwrap();
    let error = match c
        .execute("INSERT INTO t VALUES (1)", QueryOptions::default())
        .await
    {
        Ok(_) => panic!("pre-cancelled write must never execute"),
        Err(error) => error,
    };
    assert_eq!(error.kind, ErrorKind::Cancelled);
    let mut result = c
        .execute("SELECT count(*) FROM t", QueryOptions::default())
        .await
        .unwrap();
    pending.cancel().await.unwrap();
    assert_eq!(
        result.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(0)
    );
}

#[tokio::test]
async fn primary_key_nullability_matches_sqlite_table_semantics() {
    let mut c = connect().await;
    for sql in [
        "CREATE TABLE nullable_pk(id TEXT PRIMARY KEY)",
        "CREATE TABLE rowid_pk(id INTEGER PRIMARY KEY)",
        "CREATE TABLE required_pk(id TEXT PRIMARY KEY) WITHOUT ROWID",
        "CREATE TABLE descending_pk(id INTEGER PRIMARY KEY DESC)",
        "CREATE TABLE strict_pk(id TEXT PRIMARY KEY) STRICT",
        "CREATE TABLE composite_pk(id INTEGER, other TEXT, PRIMARY KEY(id,other))",
    ] {
        run(&mut c, sql, true).await;
    }
    run(&mut c, "INSERT INTO nullable_pk VALUES(NULL)", true).await;
    for (table, nullable) in [
        ("nullable_pk", true),
        ("rowid_pk", false),
        ("required_pk", false),
        ("descending_pk", true),
        ("strict_pk", false),
        ("composite_pk", true),
    ] {
        let objects = c
            .load_metadata(Some(ObjectId(format!("[\"main\",\"{table}\"]"))))
            .await
            .unwrap();
        let column = objects
            .iter()
            .find_map(|object| object.column.as_ref())
            .unwrap();
        assert_eq!(column.nullable, Some(nullable), "{table}");
    }
}

#[tokio::test]
async fn bounded_pages_preserve_every_row_and_reject_tiny_budget_without_advancing() {
    let mut c = connect().await;
    let mut r = c.execute("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<31) SELECT x, printf('%0500d',x), zeroblob(500) FROM n", QueryOptions::default()).await.unwrap();
    assert_eq!(
        r.fetch_page_bounded(PageSize::default(), 1)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::ResourceLimit
    );
    let mut seen = 0;
    loop {
        let page = r
            .fetch_page_bounded(PageSize::default(), 1024)
            .await
            .unwrap();
        assert!(page.estimated_bytes() <= 1024);
        assert!(!page.rows.is_empty());
        for row in page.rows {
            seen += 1;
            assert_eq!(row[0], Value::Integer(seen));
            for (i, value) in row.into_iter().enumerate().skip(1) {
                let value = match value {
                    Value::Deferred { handle, .. } => r.load_value(handle).await.unwrap(),
                    value => value,
                };
                if i == 1 {
                    assert_eq!(value, Value::Text(format!("{seen:0500}")));
                } else {
                    assert_eq!(value, Value::Binary(vec![0; 500]));
                }
            }
        }
        if !page.has_more {
            break;
        }
    }
    assert_eq!(seen, 31);
}

#[tokio::test]
async fn bounded_wide_rows_defer_payload_and_keep_lookahead_on_budget_error() {
    let mut c = connect().await;
    let sql = format!(
        "SELECT {} UNION ALL SELECT {}",
        vec!["printf('%01000d',42)"; 80].join(","),
        vec!["printf('%01000d',43)"; 80].join(",")
    );
    let mut r = c.execute(&sql, QueryOptions::default()).await.unwrap();
    let limit = 80 * std::mem::size_of::<Value>() + 2048;
    let first = r
        .fetch_page_bounded(PageSize::default(), limit)
        .await
        .unwrap();
    assert_eq!(first.rows.len(), 1);
    assert!(first.has_more);
    assert!(first.estimated_bytes() <= limit);
    assert!(
        first.rows[0]
            .iter()
            .all(|v| matches!(v, Value::Deferred { .. }))
    );
    assert_eq!(
        r.fetch_page_bounded(PageSize::default(), 256)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::ResourceLimit
    );
    let second = r
        .fetch_page_bounded(PageSize::default(), limit)
        .await
        .unwrap();
    assert_eq!(second.index, 1);
    assert_eq!(second.rows.len(), 1);
    assert!(!second.has_more);
    let Value::Deferred { handle, .. } = second.rows[0][79] else {
        panic!("expected deferred text")
    };
    assert_eq!(
        r.load_value(handle).await.unwrap(),
        Value::Text(format!("{:01000}", 43))
    );
}

#[tokio::test]
async fn bounded_schema_rejection_precedes_returning_write_and_connection_recovers() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE bounded_schema(x)", false).await;
    let sql = format!(
        "INSERT INTO bounded_schema VALUES(1) RETURNING x AS \"{}\"",
        "a".repeat(4096)
    );
    match c.execute_bounded(&sql, QueryOptions::default(), 256).await {
        Err(error) => assert_eq!(error.kind, ErrorKind::ResourceLimit),
        Ok(_) => panic!("oversized schema accepted"),
    }
    let mut cursor = c
        .execute(
            "SELECT count(*) FROM bounded_schema",
            QueryOptions::default(),
        )
        .await
        .unwrap();
    let page = cursor.fetch_page(PageSize::default()).await.unwrap();
    assert_eq!(page.rows, vec![vec![Value::Integer(0)]]);
    assert!(!page.has_more);
    assert!(
        cursor
            .retained_bytes_after_completion()
            .is_some_and(|bytes| bytes < 128 * 1024)
    );
}

#[tokio::test]
async fn deferred_reader_survives_cursor_and_connection_and_bounds_chunks() {
    let mut c = connect().await;
    let mut r = c
        .execute(
            "SELECT replace(hex(zeroblob(40000)), '0', '界'), zeroblob(200000)",
            Default::default(),
        )
        .await
        .unwrap();
    let reader = r
        .deferred_reader()
        .expect("SQLite supplies independent reader");
    let page = r.fetch_page(PageSize::default()).await.unwrap();
    r.close().await.unwrap();
    drop(r);
    let mut next = c
        .execute("SELECT zeroblob(300000)", Default::default())
        .await
        .unwrap();
    next.fetch_page(PageSize::default()).await.unwrap();
    next.close().await.unwrap();
    c.close().await.unwrap();
    tokio::task::spawn_blocking(move || {
        for (column, expected) in ["界".repeat(80000).into_bytes(), vec![0; 200000]]
            .into_iter()
            .enumerate()
        {
            let Value::Deferred { handle, .. } = page.rows[0][column] else {
                panic!("deferred")
            };
            let mut bytes = Vec::new();
            while bytes.len() < expected.len() {
                let chunk = reader.read_chunk(handle, bytes.len() as u64, 997).unwrap();
                assert!(chunk.bytes.len() <= 997);
                assert_eq!(chunk.total_bytes, expected.len() as u64);
                assert_eq!(
                    chunk.kind,
                    if column == 0 {
                        DeferredKind::Text
                    } else {
                        DeferredKind::Binary
                    }
                );
                bytes.extend(chunk.bytes);
            }
            assert_eq!(bytes, expected);
            assert!(
                reader
                    .read_chunk(handle, expected.len() as u64, 1)
                    .unwrap()
                    .bytes
                    .is_empty()
            );
            assert!(
                reader
                    .read_chunk(handle, expected.len() as u64 + 1, 1)
                    .is_err()
            );
            assert!(reader.read_chunk(handle, 0, 0).is_err());
            assert!(
                reader
                    .read_chunk(handle, 0, MAX_VALUE_CHUNK_BYTES + 1)
                    .is_err()
            );
            assert!(
                reader
                    .read_chunk(
                        Handle {
                            generation: handle.generation + 1,
                            ..handle
                        },
                        0,
                        1
                    )
                    .is_err()
            );
            assert!(
                reader
                    .read_chunk(
                        Handle {
                            slot: handle.slot + 1,
                            ..handle
                        },
                        0,
                        1
                    )
                    .is_err()
            );
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn execution_summary_reports_native_transaction_state() {
    let mut c = connect().await;
    for (sql, manual, expected) in [
        ("CREATE TABLE state_test(x)", false, false),
        ("BEGIN", false, true),
        ("INSERT INTO state_test VALUES(1)", false, true),
        ("SAVEPOINT nested", false, true),
        ("RELEASE nested", false, true),
        ("COMMIT", false, false),
        ("SAVEPOINT outermost", false, true),
        ("RELEASE outermost", false, false),
        ("BEGIN", false, true),
        ("ROLLBACK", false, false),
        ("INSERT INTO state_test VALUES(2)", true, true),
        ("SAVEPOINT manual_nested", true, true),
        ("ROLLBACK TO manual_nested", true, true),
        ("COMMIT", true, false),
        ("INSERT INTO state_test VALUES(3)", true, true),
        ("ROLLBACK", true, false),
    ] {
        let mut cursor = c
            .execute(
                sql,
                QueryOptions {
                    auto_commit: !manual,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(cursor.summary().transaction_active, Some(expected), "{sql}");
        cursor.close().await.unwrap();
    }
}

#[tokio::test]
async fn object_inspection_reports_real_defaults_indexes_and_foreign_key_targets() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE parent(id INTEGER PRIMARY KEY)", false).await;
    run(&mut c, "CREATE TABLE \"dữ\"\" liệu\" (id INTEGER PRIMARY KEY, label TEXT NOT NULL DEFAULT '', parent_id INTEGER REFERENCES parent(id) ON DELETE CASCADE)", false).await;
    run(
        &mut c,
        "CREATE UNIQUE INDEX \"label odd\" ON \"dữ\"\" liệu\"(label) WHERE label <> ''",
        false,
    )
    .await;
    let objects = c
        .load_metadata(Some(ObjectId(r#"["main","dữ\" liệu"]"#.into())))
        .await
        .unwrap();
    let property = |kind, name: &str, key: &str| {
        objects
            .iter()
            .find(|o| o.kind == kind && o.name == name)
            .unwrap()
            .properties
            .iter()
            .find(|p| p.name == key)
            .map(|p| p.value.clone())
    };
    assert_eq!(
        property(ObjectKind::Column, "label", "Default"),
        Some("''".into())
    );
    assert_eq!(
        property(ObjectKind::Index, "label odd", "Unique"),
        Some("Yes".into())
    );
    assert_eq!(
        property(ObjectKind::Index, "label odd", "Partial"),
        Some("Yes".into())
    );
    assert_eq!(
        property(ObjectKind::Index, "label odd", "Columns"),
        Some("\"label\"".into())
    );
    assert_eq!(
        property(ObjectKind::ForeignKey, "parent_id", "References"),
        Some("\"main\".\"parent\" (\"id\")".into())
    );
    assert_eq!(
        property(ObjectKind::ForeignKey, "parent_id", "On delete"),
        Some("CASCADE".into())
    );
    assert_eq!(
        property(ObjectKind::ForeignKey, "parent_id", "Definition"),
        Some("FOREIGN KEY (\"parent_id\") REFERENCES \"main\".\"parent\" (\"id\")".into())
    );
}

#[tokio::test]
async fn object_graph_reports_direct_composite_self_and_parallel_foreign_keys() {
    let mut c = connect().await;
    run(&mut c, "PRAGMA foreign_keys=ON", false).await;
    run(
        &mut c,
        "CREATE TABLE parent(a INTEGER, b TEXT, PRIMARY KEY(a,b))",
        false,
    )
    .await;
    run(&mut c, "CREATE TABLE focus(id INTEGER PRIMARY KEY, a INTEGER, b TEXT, other INTEGER, FOREIGN KEY(a,b) REFERENCES parent(a,b), FOREIGN KEY(other) REFERENCES focus(id), FOREIGN KEY(a) REFERENCES parent(a))", false).await;
    run(
        &mut c,
        "CREATE TABLE child(id INTEGER, focus_id INTEGER REFERENCES focus(id))",
        false,
    )
    .await;
    run(
        &mut c,
        "CREATE TABLE second_hop(id INTEGER REFERENCES child(id))",
        false,
    )
    .await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","focus"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Available);
    assert!(graph.warnings.is_empty());
    assert_eq!(graph.tables.len(), 3);
    assert_eq!(graph.edges.len(), 4);
    assert!(
        !graph
            .tables
            .iter()
            .any(|t| t.qualified_name.contains("second_hop"))
    );
    let parent = graph
        .tables
        .iter()
        .find(|t| t.qualified_name == "\"main\".\"parent\"")
        .unwrap();
    assert_eq!(
        parent
            .columns
            .iter()
            .map(|c| (&*c.name, &*c.database_type, c.primary_key))
            .collect::<Vec<_>>(),
        vec![("a", "INTEGER", true), ("b", "TEXT", true)]
    );
    let composite = graph
        .edges
        .iter()
        .find(|e| e.source_columns == ["a", "b"])
        .unwrap();
    assert_eq!(composite.target_columns, ["a", "b"]);
    assert_eq!(composite.target_id, parent.id);
    assert!(graph.edges.iter().any(|e| e.source_id == e.target_id
        && e.source_columns == ["other"]
        && e.target_columns == ["id"]));
    assert!(
        graph
            .edges
            .iter()
            .any(|e| e.source_columns == ["focus_id"] && e.target_columns == ["id"])
    );
    let focus = graph
        .tables
        .iter()
        .find(|t| t.qualified_name == "\"main\".\"focus\"")
        .unwrap();
    assert!(
        focus
            .columns
            .iter()
            .find(|c| c.name == "a")
            .unwrap()
            .foreign_key
    );
    assert!(
        focus
            .columns
            .iter()
            .find(|c| c.name == "id")
            .unwrap()
            .primary_key
    );
}

#[tokio::test]
async fn object_graph_keeps_known_edge_when_target_table_is_missing() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE orphan(id INTEGER, missing_id INTEGER REFERENCES absent(id))",
        false,
    )
    .await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","orphan"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.edges[0].source_columns, ["missing_id"]);
    assert_eq!(graph.edges[0].target_columns, ["id"]);
    assert_eq!(graph.tables.len(), 2);
    assert!(
        graph
            .tables
            .iter()
            .any(|t| t.qualified_name == "\"main\".\"absent\"" && t.columns.is_empty())
    );
    assert!(graph.warnings.iter().any(|w| w.contains("absent")));
}

#[tokio::test]
async fn object_graph_with_no_foreign_keys_contains_only_selected_table() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE standalone(id INTEGER PRIMARY KEY, title TEXT)",
        false,
    )
    .await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","standalone"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Available);
    assert_eq!(graph.tables.len(), 1);
    assert_eq!(graph.tables[0].columns.len(), 2);
    assert!(graph.edges.is_empty());
}

#[tokio::test]
async fn object_graph_does_not_draw_a_declared_but_missing_target_column() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE parent(id INTEGER PRIMARY KEY)", false).await;
    run(
        &mut c,
        "CREATE TABLE child(x INTEGER REFERENCES parent(absent))",
        false,
    )
    .await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","child"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert!(graph.edges[0].target_columns.is_empty());
    assert!(graph.warnings.iter().any(|w| w.contains("absent")));
}

#[tokio::test]
async fn object_graph_keeps_a_box_for_each_known_edge_past_detailed_table_limit() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE focus(id INTEGER PRIMARY KEY)", false).await;
    for index in 0..65 {
        run(
            &mut c,
            &format!("CREATE TABLE child_{index}(focus_id INTEGER REFERENCES focus(id))"),
            false,
        )
        .await;
    }
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","focus"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert_eq!(graph.edges.len(), 65);
    assert_eq!(graph.tables.len(), 66);
    for edge in &graph.edges {
        assert!(graph.tables.iter().any(|table| table.id == edge.source_id));
        assert!(graph.tables.iter().any(|table| table.id == edge.target_id));
    }
    assert!(graph.tables.iter().any(|table| table.columns.is_empty()));
}

#[tokio::test]
async fn object_graph_scan_limit_names_the_first_unscanned_table() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE focus(id INTEGER PRIMARY KEY)", false).await;
    for index in 0..512 {
        run(
            &mut c,
            &format!("CREATE TABLE t_{index:03}(id INTEGER)"),
            false,
        )
        .await;
    }
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","focus"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert_eq!(graph.tables.len(), 1);
    assert!(
        graph
            .warnings
            .iter()
            .any(|warning| warning.contains("t_511"))
    );
}

#[tokio::test]
async fn object_graph_resolves_case_insensitive_sqlite_fk_targets_in_both_directions() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE parent(id INTEGER PRIMARY KEY)", false).await;
    run(
        &mut c,
        "CREATE TABLE child(parent_id INTEGER REFERENCES Parent(id))",
        false,
    )
    .await;
    let parent_id = ObjectId(r#"["main","parent"]"#.into());
    let child_id = ObjectId(r#"["main","child"]"#.into());
    for selected in [&parent_id, &child_id] {
        let graph = c.load_object_graph(selected).await.unwrap();
        assert_eq!(graph.availability, MetadataAvailability::Available);
        assert_eq!(graph.tables.len(), 2);
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].source_id, child_id);
        assert_eq!(graph.edges[0].target_id, parent_id);
        assert_eq!(graph.edges[0].source_columns, ["parent_id"]);
        assert_eq!(graph.edges[0].target_columns, ["id"]);
    }
}

#[tokio::test]
async fn object_graph_marks_each_related_tables_other_foreign_keys() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE focus(id INTEGER PRIMARY KEY)", false).await;
    run(
        &mut c,
        "CREATE TABLE outside(id INTEGER PRIMARY KEY)",
        false,
    )
    .await;
    run(&mut c, "CREATE TABLE related(focus_id INTEGER REFERENCES focus(id), outside_id INTEGER REFERENCES outside(id))", false).await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","focus"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.tables.len(), 2);
    assert_eq!(graph.edges.len(), 1);
    let related = graph
        .tables
        .iter()
        .find(|table| table.qualified_name == "\"main\".\"related\"")
        .unwrap();
    assert!(
        related
            .columns
            .iter()
            .find(|column| column.name == "focus_id")
            .unwrap()
            .foreign_key
    );
    assert!(
        related
            .columns
            .iter()
            .find(|column| column.name == "outside_id")
            .unwrap()
            .foreign_key
    );
}

#[tokio::test]
async fn object_graph_canonicalizes_foreign_key_column_names() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE Parent(Id INTEGER PRIMARY KEY)", false).await;
    run(
        &mut c,
        "CREATE TABLE Child(Parent_ID INTEGER, FOREIGN KEY(pArEnT_iD) REFERENCES parent(iD))",
        false,
    )
    .await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","Child"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Available);
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.edges[0].source_columns, ["Parent_ID"]);
    assert_eq!(graph.edges[0].target_columns, ["Id"]);
    let child = graph
        .tables
        .iter()
        .find(|table| table.qualified_name == "\"main\".\"Child\"")
        .unwrap();
    assert!(child.columns[0].foreign_key);
}

#[tokio::test]
async fn object_graph_bounds_aggregate_column_type_text() {
    let mut c = connect().await;
    let long_type = "T".repeat(8192);
    let columns = (0..160)
        .map(|index| format!("c{index} {long_type}"))
        .collect::<Vec<_>>()
        .join(",");
    run(&mut c, &format!("CREATE TABLE huge({columns})"), false).await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","huge"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert!(
        graph
            .warnings
            .iter()
            .any(|warning| warning.contains("huge"))
    );
    assert!(graph.tables[0].columns.len() < 160);
    assert!(serde_json::to_vec(&graph).unwrap().len() <= 1024 * 1024);
}

#[tokio::test]
async fn object_graph_reports_single_oversized_declared_type_as_incomplete() {
    let mut c = connect().await;
    let declared_type = "T".repeat(950 * 1024);
    run(
        &mut c,
        &format!("CREATE TABLE giant_type(value {declared_type})"),
        false,
    )
    .await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","giant_type"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert_eq!(graph.tables.len(), 1);
    assert!(graph.tables[0].columns.is_empty());
    assert!(
        graph
            .warnings
            .iter()
            .any(|warning| warning.contains("giant_type"))
    );
    assert!(serde_json::to_vec(&graph).unwrap().len() <= 1024 * 1024);
}

#[tokio::test]
async fn object_graph_does_not_expose_partial_composite_fk_at_row_limit() {
    let mut c = connect().await;
    let names = (0..1025)
        .map(|index| format!("c{index}"))
        .collect::<Vec<_>>();
    let parent_columns = names
        .iter()
        .map(|name| format!("{name} INTEGER"))
        .collect::<Vec<_>>()
        .join(",");
    let child_columns = parent_columns.clone();
    let columns = names.join(",");
    run(
        &mut c,
        &format!("CREATE TABLE parent({parent_columns}, PRIMARY KEY({columns}))"),
        false,
    )
    .await;
    run(&mut c, &format!("CREATE TABLE child({child_columns}, FOREIGN KEY({columns}) REFERENCES parent({columns}))"), false).await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main","child"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Unavailable);
    assert_eq!(graph.edges.len(), 1);
    assert!(graph.edges[0].source_columns.is_empty());
    assert!(graph.edges[0].target_columns.is_empty());
    assert!(
        graph
            .warnings
            .iter()
            .any(|warning| warning.contains(&graph.edges[0].id))
    );
}

#[tokio::test]
async fn object_ddl_rejects_oversized_display_without_returning_a_partial_definition() {
    let mut c = connect().await;
    run(
        &mut c,
        &format!(
            "CREATE TABLE large_definition(x TEXT DEFAULT '{}')",
            "x".repeat(1024 * 1024)
        ),
        false,
    )
    .await;
    let result = c
        .object_ddl(&ObjectId(r#"["main","large_definition"]"#.into()))
        .await;
    assert!(matches!(result, Err(ref error) if error.kind == ErrorKind::ResourceLimit));
}

#[tokio::test]
async fn bounded_object_pages_preserve_sql_cursor_and_manual_transaction() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE \"dữ\"\" liệu\"(x)", false).await;
    run(&mut c, "INSERT INTO \"dữ\"\" liệu\" WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<250) SELECT x*10 FROM n", true).await;
    let mut sql = c.execute("WITH RECURSIVE n(x) AS (VALUES(101) UNION ALL SELECT x+1 FROM n WHERE x<350) SELECT x FROM n", QueryOptions {auto_commit:false,..Default::default()}).await.unwrap();
    let first = sql.fetch_page(PageSize::new(100).unwrap()).await.unwrap();
    assert_eq!(first.rows[0], vec![Value::Integer(101)]);
    assert_eq!(first.rows[99], vec![Value::Integer(200)]);
    let mut object = c
        .open_object(
            &ObjectId(r#"["main","dữ\" liệu"]"#.into()),
            &ObjectDataTime::Current,
            4096,
        )
        .await
        .unwrap();
    let page = object
        .fetch_page_bounded(PageSize::new(100).unwrap(), 65536)
        .await
        .unwrap();
    assert_eq!(page.rows[0], vec![Value::Integer(10)]);
    assert_eq!(page.rows[99], vec![Value::Integer(1000)]);
    assert!(page.has_more);
    assert_eq!(object.summary().transaction_active, Some(true));
    assert_eq!(
        sql.fetch_page(PageSize::new(100).unwrap())
            .await
            .unwrap()
            .rows[0],
        vec![Value::Integer(201)]
    );
    let page = object
        .fetch_page_bounded(PageSize::new(100).unwrap(), 65536)
        .await
        .unwrap();
    assert_eq!(page.rows[0], vec![Value::Integer(1010)]);
    assert!(page.has_more);
    let page = object
        .fetch_page_bounded(PageSize::new(100).unwrap(), 65536)
        .await
        .unwrap();
    assert_eq!(page.rows.last().unwrap(), &vec![Value::Integer(2500)]);
    assert!(!page.has_more);
    object.close().await.unwrap();
    sql.close().await.unwrap();
    c.rollback().await.unwrap();
    let mut check = c
        .execute("SELECT x FROM \"dữ\"\" liệu\"", Default::default())
        .await
        .unwrap();
    assert!(
        check
            .fetch_page(PageSize::default())
            .await
            .unwrap()
            .rows
            .is_empty()
    );
}

#[tokio::test]
async fn metadata_bounds_repeated_long_parent_names_and_retains_small_unicode_objects() {
    let mut c = connect().await;
    for width in [45, 2000] {
        let table = format!("{}{width}", "表".repeat(2730));
        let columns = (0..width)
            .map(|i| format!("c{i} TEXT"))
            .collect::<Vec<_>>()
            .join(",");
        run(
            &mut c,
            &format!("CREATE TABLE \"{table}\"({columns})"),
            false,
        )
        .await;
        let result = c
            .load_metadata(Some(ObjectId(
                serde_json::to_string(&["main", &table]).unwrap(),
            )))
            .await;
        assert!(
            matches!(result,Err(error) if error.kind==ErrorKind::ResourceLimit),
            "complete repeated identity storage must fit the metadata budget"
        );
    }
    run(
        &mut c,
        "CREATE TABLE \"小表\"(first TEXT DEFAULT 'actual', second INTEGER)",
        false,
    )
    .await;
    let objects = c
        .load_metadata(Some(ObjectId(r#"["main","小表"]"#.into())))
        .await
        .unwrap();
    assert_eq!(
        objects
            .iter()
            .filter(|o| o.kind == ObjectKind::Column)
            .count(),
        2
    );
    let first = objects.iter().find(|o| o.name == "first").unwrap();
    assert_eq!(first.parent.as_ref().unwrap().0, r#"["main","小表"]"#);
    assert_eq!(first.qualified_name, "\"main\".\"小表\".\"first\"");
    assert_eq!(
        first
            .properties
            .iter()
            .find(|p| p.name == "Default")
            .unwrap()
            .value,
        "'actual'"
    );
}
#[tokio::test]
async fn cancel_interrupts_a_suspended_query_after_metadata_work() {
    let mut c = connect().await;
    let cancel = c.cancellation_handle();
    let mut r = c
        .execute(
            "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<100000000) \
             SELECT x FROM n WHERE x <= 150 OR x > 99999990",
            Default::default(),
        )
        .await
        .unwrap();
    let first = r.fetch_page(PageSize::new(100).unwrap()).await.unwrap();
    assert_eq!(first.rows.len(), 100);
    let roots = c.load_metadata(None).await;
    assert!(roots.is_ok(), "{roots:?}");
    let (page, ()) = tokio::join!(r.fetch_page(PageSize::new(100).unwrap()), async {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        cancel.cancel().await.unwrap();
    });
    assert_eq!(page.unwrap_err().kind, ErrorKind::Cancelled);
}
#[tokio::test]
async fn timeout_interrupts_a_suspended_query_after_metadata_work() {
    let mut c = connect().await;
    let mut r = c
        .execute(
            "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<100000000) \
             SELECT x FROM n WHERE x <= 150 OR x > 99999990",
            QueryOptions {
                timeout: Some(std::time::Duration::from_millis(200)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    r.fetch_page(PageSize::new(100).unwrap()).await.unwrap();
    let roots = c.load_metadata(None).await;
    assert!(roots.is_ok(), "{roots:?}");
    assert_eq!(
        r.fetch_page(PageSize::new(100).unwrap())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Timeout
    );
}
#[tokio::test]
async fn table_children_list_triggers_with_timing_event_and_definition() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, total REAL)",
        false,
    )
    .await;
    run(&mut c, "CREATE TABLE audit (id INTEGER)", false).await;
    run(
        &mut c,
        "CREATE TRIGGER \"after\" AFTER UPDATE OF total ON orders BEGIN INSERT INTO audit VALUES (NEW.id); END",
        false,
    )
    .await;
    run(
        &mut c,
        "CREATE TRIGGER guard BEFORE DELETE ON orders BEGIN SELECT RAISE(ABORT, 'no'); END",
        false,
    )
    .await;
    let children = c
        .load_metadata(Some(ObjectId(r#"["main","orders"]"#.into())))
        .await
        .unwrap();
    let triggers: Vec<_> = children
        .iter()
        .filter(|child| child.kind == ObjectKind::Trigger)
        .map(|child| {
            let property = |name: &str| {
                child
                    .properties
                    .iter()
                    .find(|property| property.name == name)
                    .map(|property| property.value.clone())
                    .unwrap()
            };
            (
                child.id.0.clone(),
                child.name.clone(),
                property("Timing"),
                property("Event"),
                property("Definition"),
            )
        })
        .collect();
    assert_eq!(
        triggers,
        [
            (
                r#"["main","orders","trigger","after"]"#.to_string(),
                "after".to_string(),
                "AFTER".to_string(),
                "UPDATE".to_string(),
                "CREATE TRIGGER \"main\".\"after\" AFTER UPDATE OF total ON orders BEGIN INSERT INTO audit VALUES (NEW.id); END".to_string()
            ),
            (
                r#"["main","orders","trigger","guard"]"#.to_string(),
                "guard".to_string(),
                "BEFORE".to_string(),
                "DELETE".to_string(),
                "CREATE TRIGGER \"main\".\"guard\" BEFORE DELETE ON orders BEGIN SELECT RAISE(ABORT, 'no'); END".to_string()
            ),
        ]
    );
}
#[tokio::test]
async fn a_trigger_in_an_attached_schema_is_recreated_in_that_schema_from_its_definition() {
    let mut c = connect().await;
    for sql in [
        "ATTACH ':memory:' AS aux",
        "CREATE TABLE main.orders (id INTEGER)",
        "CREATE TABLE aux.orders (id INTEGER)",
        "CREATE TRIGGER IF NOT EXISTS aux.[odd \"name] AFTER INSERT ON orders BEGIN SELECT 1; END",
    ] {
        run(&mut c, sql, false).await;
    }
    let children = c
        .load_metadata(Some(ObjectId(r#"["aux","orders"]"#.into())))
        .await
        .unwrap();
    let trigger = children
        .iter()
        .find(|child| child.kind == ObjectKind::Trigger)
        .unwrap();
    let definition = trigger
        .properties
        .iter()
        .find(|property| property.name == "Definition")
        .map(|property| property.value.to_string())
        .unwrap();
    assert_eq!(
        definition,
        "CREATE TRIGGER \"aux\".\"odd \"\"name\" AFTER INSERT ON orders BEGIN SELECT 1; END"
    );
    run(&mut c, "DROP TRIGGER aux.[odd \"name]", false).await;
    run(&mut c, &definition, false).await;
    let after = c
        .load_metadata(Some(ObjectId(r#"["aux","orders"]"#.into())))
        .await
        .unwrap();
    assert!(
        after
            .iter()
            .any(|child| child.kind == ObjectKind::Trigger && child.name == "odd \"name")
    );
    let main = c
        .load_metadata(Some(ObjectId(r#"["main","orders"]"#.into())))
        .await
        .unwrap();
    assert!(!main.iter().any(|child| child.kind == ObjectKind::Trigger));
}
#[tokio::test]
async fn schema_graph_lists_every_table_and_foreign_key() {
    let mut c = connect().await;
    run(
        &mut c,
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT)",
        false,
    )
    .await;
    run(
        &mut c,
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER REFERENCES Customers)",
        false,
    )
    .await;
    run(&mut c, "CREATE TABLE notes (body TEXT)", false).await;
    let graph = c
        .load_object_graph(&ObjectId(r#"["main"]"#.into()))
        .await
        .unwrap();
    assert_eq!(graph.availability, MetadataAvailability::Available);
    assert_eq!(
        graph
            .tables
            .iter()
            .map(|table| table.qualified_name.as_str())
            .collect::<Vec<_>>(),
        [
            "\"main\".\"customers\"",
            "\"main\".\"notes\"",
            "\"main\".\"orders\""
        ]
    );
    assert_eq!(graph.edges.len(), 1);
    let edge = &graph.edges[0];
    assert_eq!(edge.source_id.0, r#"["main","orders"]"#);
    assert_eq!(edge.target_id.0, r#"["main","customers"]"#);
    assert_eq!(
        (edge.source_columns.clone(), edge.target_columns.clone()),
        (vec!["customer_id".to_string()], vec!["id".to_string()])
    );
    assert!(graph.tables[2].columns[1].foreign_key);
    assert!(graph.tables[0].columns[0].primary_key);
}
#[tokio::test]
async fn reviewed_batch_counts_each_applied_statement() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE p(id INTEGER PRIMARY KEY)", false).await;
    let insert = |id: i64| EditStatement {
        sql: "INSERT INTO p(id) VALUES(?)".into(),
        params: vec![Value::Integer(id)],
        expected_rows: None,
    };
    let progress = EditProgress::default();
    c.apply_edit_stream(EditStream {
        progress: progress.clone(),
        ..EditStream::from(EditBatch {
            statements: vec![insert(1), insert(2), insert(3)],
        })
    })
    .await
    .unwrap();
    assert_eq!(progress.statements(), 3);
    let failed = EditProgress::default();
    assert!(
        c.apply_edit_stream(EditStream {
            progress: failed.clone(),
            ..EditStream::from(EditBatch {
                statements: vec![insert(4), insert(1), insert(5)],
            })
        })
        .await
        .is_err()
    );
    assert_eq!(failed.statements(), 1);
}
#[tokio::test]
async fn a_stream_that_closes_before_its_end_rolls_back_every_chunk() {
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE p(id INTEGER PRIMARY KEY)", false).await;
    let (sender, chunks) = tokio::sync::mpsc::channel(2);
    sender
        .send(Ok(EditChunk::Rows(vec![EditStatement {
            sql: "INSERT INTO p(id) VALUES(1)".into(),
            params: Vec::new(),
            expected_rows: None,
        }])))
        .await
        .unwrap();
    drop(sender);
    let error = c
        .apply_edit_stream(EditStream {
            chunks,
            progress: EditProgress::default(),
            cancel: EditCancel::default(),
        })
        .await
        .unwrap_err();
    assert_eq!(error.message, "The edit stream closed before its end");
    let mut result = c
        .execute("SELECT count(*) FROM p", QueryOptions::default())
        .await
        .unwrap();
    assert_eq!(
        result.fetch_page(PageSize::default()).await.unwrap().rows[0][0],
        Value::Integer(0)
    );
    result.close().await.unwrap();
}

#[tokio::test]
async fn a_restore_replaces_everything_or_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let saved = folder.path().join("saved.sqlite");
    let db = rusqlite::Connection::open(&saved).unwrap();
    db.execute_batch("CREATE TABLE kept (v BLOB); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000) INSERT INTO kept SELECT randomblob(4000) FROM n;")
        .unwrap();
    drop(db);
    let mut c = connect().await;
    run(&mut c, "CREATE TABLE old (id INTEGER)", false).await;

    let handle = c.cancellation_handle();
    handle.cancel().await.unwrap();
    let error = c.restore_database(&saved).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    run(&mut c, "SELECT id FROM old", false).await;

    let bytes = std::fs::read(&saved).unwrap();
    let cut = folder.path().join("cut.sqlite");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    c.restore_database(&cut).await.unwrap_err();
    run(&mut c, "SELECT id FROM old", false).await;

    c.restore_database(&saved).await.unwrap();
    run(&mut c, "SELECT v FROM kept", false).await;

    run(&mut c, "PRAGMA query_only = ON", false).await;
    let error = c.restore_database(&saved).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}
