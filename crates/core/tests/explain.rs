use choscordb_core::{ExplainRequest, PlanNode, explain_sql, parse_explain};
use choscordb_driver_api::{GridEditDriver, Value};

fn node(
    depth: u32,
    operation: &str,
    target: &str,
    cost: &str,
    rows: &str,
    detail: &str,
) -> PlanNode {
    PlanNode {
        depth,
        operation: operation.into(),
        target: target.into(),
        cost: cost.into(),
        rows: rows.into(),
        detail: detail.into(),
        timing: None,
    }
}

#[test]
fn each_driver_wraps_the_statement_in_its_plan_syntax() {
    assert_eq!(
        explain_sql(GridEditDriver::Postgres, " SELECT 1; ").unwrap(),
        ExplainRequest::Query("EXPLAIN (FORMAT JSON) SELECT 1".into())
    );
    assert_eq!(
        explain_sql(GridEditDriver::Mysql, "SELECT 1").unwrap(),
        ExplainRequest::Query("EXPLAIN FORMAT=JSON SELECT 1".into())
    );
    assert_eq!(
        explain_sql(GridEditDriver::Sqlite, "select 1").unwrap(),
        ExplainRequest::Query("EXPLAIN QUERY PLAN select 1".into())
    );
    assert_eq!(
        explain_sql(GridEditDriver::Sqlite, " ;").unwrap_err(),
        "Place the cursor in a statement to explain."
    );
    assert_eq!(
        explain_sql(GridEditDriver::Postgres, "explain select 1").unwrap_err(),
        "The statement is already an EXPLAIN statement."
    );
}

#[test]
fn oracle_sends_the_bare_statement_to_the_driver_plan_and_keeps_the_refusals() {
    for statement in [
        "SELECT 1 FROM dual",
        " SELECT 1 FROM dual; ",
        "SELECT 1 FROM dual\n/\n",
    ] {
        assert_eq!(
            explain_sql(GridEditDriver::Oracle, statement).unwrap(),
            ExplainRequest::DriverPlan("SELECT 1 FROM dual".into()),
            "{statement:?}"
        );
    }
    for empty in ["", " ;", "\n/\n"] {
        assert_eq!(
            explain_sql(GridEditDriver::Oracle, empty).unwrap_err(),
            "Place the cursor in a statement to explain.",
            "{empty:?}"
        );
    }
    assert_eq!(
        explain_sql(
            GridEditDriver::Oracle,
            "EXPLAIN PLAN FOR SELECT 1 FROM dual"
        )
        .unwrap_err(),
        "The statement is already an EXPLAIN statement."
    );
    assert_eq!(
        explain_sql(GridEditDriver::Postgres, "SELECT 1\n/").unwrap(),
        ExplainRequest::Query("EXPLAIN (FORMAT JSON) SELECT 1\n/".into())
    );
}

#[test]
fn sql_server_plans_come_from_the_driver_and_keep_exact_costs() {
    assert_eq!(
        explain_sql(GridEditDriver::SqlServer, " SELECT 1; ").unwrap(),
        ExplainRequest::DriverPlan("SELECT 1".into())
    );
    let rows = vec![vec![
        Value::Integer(0),
        Value::Text("Table Scan".into()),
        Value::Text("db.dbo.t".into()),
        Value::Decimal("0.0033".into()),
        Value::Integer(12),
        Value::Text("WHERE:(\n  [id]=1)".into()),
    ]];
    assert_eq!(
        parse_explain(GridEditDriver::SqlServer, &rows)
            .unwrap()
            .nodes,
        [node(
            0,
            "Table Scan",
            "db.dbo.t",
            "0.0033",
            "12",
            "WHERE:( [id]=1)"
        )]
    );
}

#[test]
fn oracle_plan_rows_map_to_plan_nodes_in_order() {
    let rows = vec![
        vec![
            Value::Integer(0),
            Value::Text("SELECT STATEMENT".into()),
            Value::Text(String::new()),
            Value::Integer(3),
            Value::Integer(1),
            Value::Null,
        ],
        vec![
            Value::Integer(1),
            Value::Text("TABLE ACCESS FULL".into()),
            Value::Text("HR.EMPLOYEES".into()),
            Value::Null,
            Value::Null,
            Value::Text("filter(\"SALARY\">1000)".into()),
        ],
    ];
    assert_eq!(
        parse_explain(GridEditDriver::Oracle, &rows).unwrap().nodes,
        [
            node(0, "SELECT STATEMENT", "", "3", "1", ""),
            node(
                1,
                "TABLE ACCESS FULL",
                "HR.EMPLOYEES",
                "",
                "",
                "filter(\"SALARY\">1000)"
            ),
        ]
    );
}

#[test]
fn oracle_plan_rows_outside_the_contract_are_unreadable() {
    let good = vec![
        Value::Integer(0),
        Value::Text("SELECT STATEMENT".into()),
        Value::Text(String::new()),
        Value::Null,
        Value::Null,
        Value::Null,
    ];
    let unreadable = "The database returned a plan that ChoscorDB cannot read.";
    let mut negative = good.clone();
    negative[0] = Value::Integer(-1);
    let mut text_cost = good.clone();
    text_cost[3] = Value::Text("3".into());
    let mut null_operation = good.clone();
    null_operation[1] = Value::Null;
    let mut integer_detail = good.clone();
    integer_detail[5] = Value::Integer(1);
    for row in [
        negative,
        text_cost,
        null_operation,
        integer_detail,
        good[..5].to_vec(),
    ] {
        assert_eq!(
            parse_explain(GridEditDriver::Oracle, std::slice::from_ref(&row)).unwrap_err(),
            unreadable,
            "{row:?}"
        );
    }
    assert_eq!(
        parse_explain(GridEditDriver::Oracle, &[]).unwrap_err(),
        unreadable
    );
}

#[test]
fn sqlite_plan_rows_become_a_tree_from_their_parent_ids() {
    let rows = vec![
        vec![
            Value::Integer(2),
            Value::Integer(0),
            Value::Integer(0),
            Value::Text("SCAN a".into()),
        ],
        vec![
            Value::Integer(5),
            Value::Integer(2),
            Value::Integer(0),
            Value::Text("SEARCH b USING INDEX b_a (a=?)".into()),
        ],
        vec![
            Value::Integer(9),
            Value::Integer(0),
            Value::Integer(0),
            Value::Text("USE TEMP B-TREE FOR ORDER BY".into()),
        ],
    ];
    assert_eq!(
        parse_explain(GridEditDriver::Sqlite, &rows).unwrap().nodes,
        [
            node(0, "SCAN a", "", "", "", ""),
            node(1, "SEARCH b USING INDEX b_a (a=?)", "", "", "", ""),
            node(0, "USE TEMP B-TREE FOR ORDER BY", "", "", "", ""),
        ]
    );
}

#[test]
fn postgres_json_plans_show_cost_rows_and_conditions() {
    let json = r#"[{"Plan": {"Node Type": "Hash Join", "Join Type": "Inner",
        "Startup Cost": 1.5, "Total Cost": 30.25, "Plan Rows": 12,
        "Hash Cond": "(a.id = b.a_id)",
        "Plans": [
          {"Node Type": "Seq Scan", "Relation Name": "a", "Startup Cost": 0.0,
           "Total Cost": 10.0, "Plan Rows": 100, "Filter": "(x > 1)"},
          {"Node Type": "Index Scan", "Relation Name": "b", "Index Name": "b_pkey",
           "Startup Cost": 0.25, "Total Cost": 8.5, "Plan Rows": 1}
        ]}}]"#;
    assert_eq!(
        parse_explain(GridEditDriver::Postgres, &[vec![Value::Json(json.into())]])
            .unwrap()
            .nodes,
        [
            node(
                0,
                "Hash Join",
                "",
                "1.50..30.25",
                "12",
                "Join Type: Inner · Hash Cond: (a.id = b.a_id)"
            ),
            node(1, "Seq Scan", "a", "0.00..10.00", "100", "Filter: (x > 1)"),
            node(1, "Index Scan", "b using b_pkey", "0.25..8.50", "1", ""),
        ]
    );
}

#[test]
fn mysql_json_plans_show_blocks_tables_and_costs() {
    let json = r#"{"query_block": {"select_id": 1,
        "cost_info": {"query_cost": "2.45"},
        "nested_loop": [
          {"table": {"table_name": "a", "access_type": "ALL",
             "rows_examined_per_scan": 4, "cost_info": {"prefix_cost": "0.65"},
             "attached_condition": "(`a`.`x` > 1)"}},
          {"table": {"table_name": "b", "access_type": "ref", "key": "b_a",
             "rows_examined_per_scan": 1, "cost_info": {"prefix_cost": "2.45"}}}
        ]}}"#;
    assert_eq!(
        parse_explain(GridEditDriver::Mysql, &[vec![Value::Text(json.into())]])
            .unwrap()
            .nodes,
        [
            node(0, "query block", "", "2.45", "", ""),
            node(1, "nested loop", "", "", "", ""),
            node(
                2,
                "table (ALL)",
                "a",
                "0.65",
                "4",
                "Condition: (`a`.`x` > 1)"
            ),
            node(2, "table (ref)", "b using b_a", "2.45", "1", ""),
        ]
    );
}

#[test]
fn an_unreadable_plan_is_an_error() {
    assert_eq!(
        parse_explain(GridEditDriver::Postgres, &[vec![Value::Text("{".into())]]).unwrap_err(),
        "The database returned a plan that ChoscorDB cannot read."
    );
    assert_eq!(
        parse_explain(GridEditDriver::Mysql, &[]).unwrap_err(),
        "The database returned a plan that ChoscorDB cannot read."
    );
}

fn wait(
    engine: &mut choscordb_core::Engine,
    predicate: impl Fn(&choscordb_core::Event) -> bool,
) -> choscordb_core::Event {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(event) = engine.try_event()
            && predicate(&event)
        {
            return event;
        }
        assert!(std::time::Instant::now() < until, "event timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn the_engine_explains_a_statement_without_running_it() {
    use choscordb_core::{Engine, Event};
    let mut engine = Engine::new(
        Default::default(),
        vec![std::sync::Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE t (a INTEGER); CREATE INDEX t_a ON t (a); INSERT INTO t VALUES (1);",
        )
        .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            choscordb_driver_api::ConnectionOptions::Sqlite {
                path: path.clone(),
                read_only: false,
            },
        )
        .unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    engine
        .explain(
            connection,
            GridEditDriver::Sqlite,
            "DELETE FROM t WHERE a = 1",
            3,
        )
        .unwrap();
    let event = wait(&mut engine, |event| {
        matches!(
            event,
            Event::ExplainReady { .. } | Event::ExplainFailed { .. }
        )
    });
    let Event::ExplainReady {
        request_token: 3,
        plan,
        ..
    } = event
    else {
        panic!("{event:?}");
    };
    assert!(
        plan.nodes[0]
            .operation
            .starts_with("SEARCH t USING INDEX t_a"),
        "{plan:?}"
    );
    assert_eq!(plan.summary, "1 step. The statement did not run.");
    let remaining: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
        .unwrap();
    assert_eq!(remaining, 1);
    engine
        .explain(
            connection,
            GridEditDriver::Sqlite,
            "SELECT * FROM missing",
            4,
        )
        .unwrap();
    let event = wait(&mut engine, |event| {
        matches!(
            event,
            Event::ExplainReady { .. } | Event::ExplainFailed { .. }
        )
    });
    assert!(
        matches!(&event, Event::ExplainFailed { request_token: 4, error, .. } if error.message.contains("no such table")),
        "{event:?}"
    );
    assert_eq!(
        engine.explain(connection, GridEditDriver::Sqlite, "  ", 5),
        Err("Place the cursor in a statement to explain.".into())
    );
}

struct PlanlessSqlite;

#[async_trait::async_trait]
impl choscordb_driver_api::DatabaseDriver for PlanlessSqlite {
    fn id(&self) -> &'static str {
        "sqlite"
    }
    fn capabilities(&self) -> choscordb_driver_api::DriverCapabilities {
        choscordb_driver_api::DriverCapabilities {
            explain_plans: false,
            ..choscordb_driver_sqlite::SqliteDriver.capabilities()
        }
    }
    async fn connect(
        &self,
        options: choscordb_driver_api::ConnectionOptions,
    ) -> choscordb_driver_api::Result<Box<dyn choscordb_driver_api::Connection>> {
        choscordb_driver_sqlite::SqliteDriver.connect(options).await
    }
}

#[test]
fn a_driver_without_query_plans_reports_a_typed_unsupported_error() {
    use choscordb_core::{Engine, Event};
    let mut engine = Engine::new(
        Default::default(),
        vec![std::sync::Arc::new(PlanlessSqlite)],
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let connection = engine
        .connect(
            "sqlite",
            choscordb_driver_api::ConnectionOptions::Sqlite {
                path: dir.path().join("db.sqlite"),
                read_only: false,
            },
        )
        .unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    engine
        .explain(connection, GridEditDriver::Sqlite, "SELECT 1", 7)
        .unwrap();
    let event = wait(&mut engine, |event| {
        matches!(
            event,
            Event::ExplainReady { .. } | Event::ExplainFailed { .. }
        )
    });
    assert!(
        matches!(&event, Event::ExplainFailed { request_token: 7, error, .. }
            if error.kind == choscordb_driver_api::ErrorKind::Unsupported
                && error.message == "This database driver cannot show query plans."),
        "{event:?}"
    );
}

mod driver_plan {
    use super::wait;
    use async_trait::async_trait;
    use choscordb_core::{Event, PLAN_UNSUPPORTED, PlanNode};
    use choscordb_driver_api::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone)]
    struct PlanDriver {
        rows: Option<Vec<Row>>,
        executed: Arc<AtomicUsize>,
    }
    struct PlanConnection(PlanDriver);
    struct NoopCancel;

    #[async_trait]
    impl DatabaseDriver for PlanDriver {
        fn id(&self) -> &'static str {
            "driver-plan"
        }
        fn capabilities(&self) -> DriverCapabilities {
            DriverCapabilities {
                explain_plans: true,
                ..DriverCapabilities::default()
            }
        }
        async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
            Ok(Box::new(PlanConnection(self.clone())))
        }
    }

    #[async_trait]
    impl CancelHandle for NoopCancel {
        async fn cancel(&self) -> Result<()> {
            Ok(())
        }
    }

    #[async_trait]
    impl Connection for PlanConnection {
        fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
            Arc::new(NoopCancel)
        }
        async fn execute_bounded(
            &mut self,
            _: &str,
            _: QueryOptions,
            _: usize,
        ) -> Result<Box<dyn ResultCursor>> {
            self.0.executed.fetch_add(1, Ordering::SeqCst);
            Err(DriverError::new(ErrorKind::Query, "executed"))
        }
        async fn explain_plan_rows(&mut self, _: &str) -> Result<Option<Vec<Row>>> {
            Ok(self.0.rows.clone())
        }
        async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
            Ok(vec![])
        }
        async fn commit(&mut self) -> Result<()> {
            Ok(())
        }
        async fn rollback(&mut self) -> Result<()> {
            Ok(())
        }
        async fn close(&mut self) -> Result<()> {
            Ok(())
        }
    }

    fn explain(rows: Option<Vec<Row>>, statement: &str) -> (Event, usize) {
        let executed = Arc::new(AtomicUsize::new(0));
        let driver = PlanDriver {
            rows,
            executed: Arc::clone(&executed),
        };
        let mut engine =
            choscordb_core::Engine::new(Default::default(), vec![Arc::new(driver)]).unwrap();
        let connection = engine
            .connect(
                "driver-plan",
                ConnectionOptions::Sqlite {
                    path: ":memory:".into(),
                    read_only: false,
                },
            )
            .unwrap();
        wait(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        engine
            .explain(connection, GridEditDriver::Oracle, statement, 7)
            .unwrap();
        let event = wait(&mut engine, |event| {
            matches!(
                event,
                Event::ExplainReady { .. } | Event::ExplainFailed { .. }
            )
        });
        (event, executed.load(Ordering::SeqCst))
    }

    #[test]
    fn a_driver_plan_comes_from_the_driver_hook_without_running_the_statement() {
        let rows = vec![vec![
            Value::Integer(0),
            Value::Text("DELETE STATEMENT".into()),
            Value::Text(String::new()),
            Value::Integer(2),
            Value::Integer(5),
            Value::Null,
        ]];
        let (event, executed) = explain(Some(rows), "DELETE FROM t;");
        assert_eq!(executed, 0);
        let Event::ExplainReady {
            request_token: 7,
            plan,
            ..
        } = event
        else {
            panic!("{event:?}");
        };
        assert_eq!(
            plan.nodes,
            [PlanNode {
                depth: 0,
                operation: "DELETE STATEMENT".into(),
                cost: "2".into(),
                rows: "5".into(),
                ..PlanNode::default()
            }]
        );
    }

    #[test]
    fn a_driver_without_the_hook_fails_typed_and_never_runs_the_statement() {
        let (event, executed) = explain(None, "DELETE FROM t");
        assert_eq!(executed, 0);
        let Event::ExplainFailed { error, .. } = event else {
            panic!("{event:?}");
        };
        assert_eq!(error.kind, ErrorKind::Unsupported);
        assert_eq!(error.message, PLAN_UNSUPPORTED);
    }
}

#[test]
fn duckdb_plans_read_the_json_in_the_second_column() {
    assert_eq!(
        explain_sql(GridEditDriver::Duckdb, "FROM t;").unwrap(),
        ExplainRequest::Query("EXPLAIN (FORMAT JSON) FROM t".into())
    );
    let plan = r#"[{"name": "HASH_JOIN ", "children": [{"name": "SEQ_SCAN", "children": [],
        "extra_info": {"Table": "db.main.t", "Filters": ["a>5", "b<2"], "Estimated Cardinality": "200"}}],
        "extra_info": {"Join Type": "INNER", "Estimated Cardinality": "40"}}]"#;
    let rows = vec![vec![
        Value::Text("physical_plan".into()),
        Value::Text(plan.into()),
    ]];
    assert_eq!(
        parse_explain(GridEditDriver::Duckdb, &rows).unwrap().nodes,
        [
            node(0, "HASH_JOIN", "", "", "40", "Join Type: INNER"),
            node(1, "SEQ_SCAN", "db.main.t", "", "200", "Filters: a>5, b<2"),
        ]
    );
    let text_only = vec![vec![Value::Text("physical_plan".into())]];
    assert!(parse_explain(GridEditDriver::Duckdb, &text_only).is_err());
}

#[test]
fn clickhouse_plans_come_from_the_driver() {
    assert_eq!(
        explain_sql(GridEditDriver::ClickHouse, "FROM t;").unwrap(),
        ExplainRequest::DriverPlan("FROM t".into())
    );
    let text = |value: &str| Value::Text(value.into());
    let rows = vec![
        vec![
            Value::Integer(0),
            text("Expression"),
            text(""),
            Value::Null,
            Value::Null,
            text("Projection"),
        ],
        vec![
            Value::Integer(1),
            text("ReadFromMergeTree"),
            text("db.t"),
            Value::Null,
            Value::Integer(9),
            text("Parts: 1/2"),
        ],
    ];
    assert_eq!(
        parse_explain(GridEditDriver::ClickHouse, &rows)
            .unwrap()
            .nodes,
        [
            node(0, "Expression", "", "", "", "Projection"),
            node(1, "ReadFromMergeTree", "db.t", "", "9", "Parts: 1/2"),
        ]
    );
}
