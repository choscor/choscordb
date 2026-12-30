use async_trait::async_trait;
use choscordb_core::{
    Engine, EngineConfig, Event, ExecutionGate, MeasureRequest, PlanNode, PlanReport, SafetyLevel,
    parse_measured,
};
use choscordb_driver_api::{MeasuredPlanFormat as Format, *};
use choscordb_sql_language::SqlDialect;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

const POSTGRES: &str = r#"[{"Plan": {"Node Type": "Limit", "Total Cost": 14242.02,
  "Startup Cost": 14242.01, "Plan Rows": 5, "Actual Total Time": 211.0, "Actual Rows": 5,
  "Actual Loops": 1, "Plans": [
    {"Node Type": "Aggregate", "Subplan Name": "CTE big", "Plan Rows": 20043,
     "Actual Total Time": 190.0, "Actual Rows": 20000, "Actual Loops": 1, "Plans": [
       {"Node Type": "Seq Scan", "Relation Name": "orders", "Plan Rows": 600000,
        "Actual Total Time": 47.0, "Actual Rows": 600000, "Actual Loops": 1}]},
    {"Node Type": "Nested Loop", "Plan Rows": 6681, "Actual Total Time": 210.0,
     "Actual Rows": 5, "Actual Loops": 1, "Plans": [
       {"Node Type": "CTE Scan", "CTE Name": "big", "Plan Rows": 6681,
        "Actual Total Time": 196.0, "Actual Rows": 20000, "Actual Loops": 1},
       {"Node Type": "Index Scan", "Relation Name": "customers", "Plan Rows": 1,
        "Actual Total Time": 0.0005, "Actual Rows": 1, "Actual Loops": 20000},
       {"Node Type": "Materialize", "Plan Rows": 1,
        "Actual Total Time": 0.0, "Actual Rows": 0, "Actual Loops": 0}]}]},
  "Execution Time": 212.0}]"#;

const PARALLEL: &str = r#"[{"Plan": {"Node Type": "Gather", "Plan Rows": 3,
  "Actual Total Time": 40.0, "Actual Rows": 3, "Actual Loops": 1, "Plans": [
    {"Node Type": "Seq Scan", "Relation Name": "orders", "Plan Rows": 250000,
     "Actual Total Time": 30.0, "Actual Rows": 200000, "Actual Loops": 3}]},
  "Execution Time": 41.0}]"#;

const MYSQL: &str = "-> Limit: 3 row(s)  (actual time=1.25..1.25 rows=3 loops=1)
    -> Nested loop inner join  (cost=171 rows=1485) (actual time=0.322..1.2 rows=1470 loops=1)
        -> Filter: (c.id < 50)  (cost=10.1 rows=49) (actual time=0.307..0.325 rows=49 loops=1)
            -> Index range scan on c using PRIMARY over (id < 50)  (cost=10.1 rows=49) (actual time=0.05..0.063 rows=49 loops=1)
        -> Covering index lookup on o using customer_id (customer_id=c.id)  (cost=0.32 rows=30.3) (actual time=0.003..0.01 rows=30 loops=49)
        -> Table scan on x  (cost=1 rows=1) (never executed)
";

const MARIADB: &str = r#"{"query_optimization": {"r_total_time_ms": 0.42},
  "query_block": {"select_id": 1, "cost": 0.3, "r_loops": 1, "r_total_time_ms": 0.94,
    "filesort": {"sort_key": "count(0) desc", "r_loops": 1, "r_total_time_ms": 0.01,
      "r_output_rows": 4, "temporary_table": {"nested_loop": [
        {"table": {"table_name": "c", "access_type": "range", "key": "PRIMARY", "r_loops": 1,
          "rows": 49, "r_rows": 49, "cost": 0.012, "r_table_time_ms": 0.04,
          "r_other_time_ms": 0.02, "r_engine_stats": {"pages_accessed": 6}}},
        {"table": {"table_name": "o", "access_type": "ref", "key": "customer_id",
          "r_loops": 49, "rows": 30, "r_rows": 30, "cost": 0.29, "r_table_time_ms": 0.3,
          "r_other_time_ms": 0.54}}]}}}}"#;

const DUCKDB: &str = r#"{"query": {"total_time": 0.02}, "operator": [
  {"name": "RESULT_COLLECTOR", "timing": 0.0, "children": [
    {"name": "EXPLAIN_ANALYZE", "timing": 0.0, "children": [
      {"name": "HASH_JOIN", "timing": 0.03, "intermediate_rows": 7, "extra_info": {},
       "children": [{"name": "TABLE_SCAN", "timing": 0.01, "intermediate_rows": 100,
         "extra_info": {"Table": "main.t", "Estimated Cardinality": "90"}, "children": []}]}]}]}]}"#;

fn report(format: Format, text: &str) -> PlanReport {
    let rows = match format {
        Format::DuckdbJson => vec![vec![
            Value::Text("analyzed_plan".into()),
            Value::Text(text.into()),
        ]],
        _ => vec![vec![Value::Text(text.into())]],
    };
    parse_measured(format, &rows).unwrap()
}

fn line(node: &PlanNode) -> String {
    let timing = node.timing.clone().unwrap_or_default();
    format!(
        "{}{}|{}|{}|{}|{:.0}%{}",
        " ".repeat(node.depth as usize),
        node.operation,
        node.target,
        timing.time,
        timing.rows,
        timing.share * 100.0,
        if timing.slowest { "|slowest" } else { "" }
    )
}

fn lines(report: &PlanReport) -> Vec<String> {
    report.nodes.iter().map(line).collect()
}

#[test]
fn postgres_timings_count_a_shared_subquery_once() {
    let report = report(Format::PostgresJson, POSTGRES);
    assert_eq!(
        lines(&report),
        [
            "Limit||1.00 ms|5|0%",
            " Aggregate||143 ms|20000|68%|slowest",
            "  Seq Scan|orders|47 ms|600000|22%",
            " Nested Loop||4.00 ms|5|2%",
            "  CTE Scan|big|6.00 ms|20000|3%",
            "  Index Scan|customers|10 ms|20000|5%",
            "  Materialize||Did not run||0%",
        ]
    );
    assert_eq!(
        report.summary,
        "7 steps. Ran in 212 ms. Slowest: Aggregate, 68% of the time."
    );
    let timing = |index: usize| report.nodes[index].timing.clone().unwrap().description;
    assert_eq!(
        timing(1),
        "This step took 143 ms, 68% of the time. With the steps below it: 190 ms."
    );
    assert_eq!(
        timing(5),
        "This step took 10 ms, 5% of the time. It ran 20000 times."
    );
    assert_eq!(timing(6), "The database did not need this step.");
}

#[test]
fn postgres_parallel_steps_show_elapsed_time_and_all_rows() {
    assert_eq!(
        lines(&report(Format::PostgresJson, PARALLEL)),
        [
            "Gather||10 ms|3|25%",
            " Seq Scan|orders|30 ms|600000|75%|slowest",
        ]
    );
    assert_eq!(
        report(Format::PostgresJson, PARALLEL).nodes[1].rows,
        "750000"
    );
}

#[test]
fn mysql_timings_multiply_by_loops_and_keep_the_estimates() {
    let report = report(Format::MysqlTree, MYSQL);
    assert_eq!(
        lines(&report),
        [
            "Limit||0.05 ms|3|4%",
            " Nested loop inner join||0.39 ms|1470|31%",
            "  Filter||0.26 ms|49|21%",
            "   Index range scan|c using PRIMARY|0.06 ms|49|5%",
            "  Covering index lookup|o using customer_id|0.49 ms|1470|39%|slowest",
            "  Table scan|x|Did not run||0%",
        ]
    );
    assert_eq!(report.nodes[1].cost, "171");
    assert_eq!(report.nodes[1].rows, "1485");
    assert_eq!(report.nodes[2].detail, "(c.id < 50)");
    assert_eq!(report.nodes[4].rows, "1485");
    assert_eq!(
        report.summary,
        "6 steps. Ran in 1.25 ms. Slowest: Covering index lookup on o using customer_id, 39% of the time."
    );
}

#[test]
fn mysql_statements_without_a_tree_fail_typed() {
    let rows = [vec![Value::Text(
        "-> <not executable by iterator executor>\n".into(),
    )]];
    assert_eq!(
        parse_measured(Format::MysqlTree, &rows).unwrap_err(),
        "MySQL cannot measure this statement."
    );
}

#[test]
fn mariadb_timings_come_from_each_block_and_table() {
    let report = report(Format::MariadbJson, MARIADB);
    let shown = lines(&report);
    assert!(shown[0].starts_with("query block||0.03 ms"), "{shown:#?}");
    assert!(
        shown.iter().any(
            |line| line.contains("table (ref)|o using customer_id|0.84 ms|1470")
                && line.ends_with("slowest")
        ),
        "{shown:#?}"
    );
    assert!(
        report.summary.contains("Ran in 0.94 ms."),
        "{}",
        report.summary
    );
    assert!(
        !shown
            .iter()
            .any(|line| line.contains("optimization") || line.contains("engine")),
        "{shown:#?}"
    );
}

#[test]
fn duckdb_timings_skip_the_wrappers_and_say_what_they_add() {
    let report = report(Format::DuckdbJson, DUCKDB);
    assert_eq!(
        lines(&report),
        [
            "HASH_JOIN||30 ms|7|75%|slowest",
            " TABLE_SCAN|main.t|10 ms|100|25%",
        ]
    );
    assert_eq!(
        report.summary,
        "2 steps. Ran in 20 ms. Slowest: HASH_JOIN, 75% of the time. Step times add the work of all threads."
    );
}

#[test]
fn unreadable_measured_plans_are_typed_failures() {
    for format in [
        Format::PostgresJson,
        Format::MysqlTree,
        Format::MariadbJson,
        Format::DuckdbJson,
    ] {
        assert!(parse_measured(format, &[]).is_err());
        assert!(parse_measured(format, &[vec![Value::Null, Value::Null]]).is_err());
        assert!(
            parse_measured(
                format,
                &[vec![Value::Text("{}".into()), Value::Text("[]".into())]]
            )
            .is_err()
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Plan,
    Refuse,
    Wait,
    Deaf,
}

struct Server {
    reply: Reply,
    ran: Mutex<Vec<String>>,
    running: Mutex<bool>,
    stop: Notify,
}
struct Fake(Arc<Server>);
struct Session(Arc<Server>);
struct Cancel(Arc<Server>);
struct Cursor;

#[async_trait]
impl DatabaseDriver for Fake {
    fn id(&self) -> &'static str {
        "postgres"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            explain_plans: true,
            ..Default::default()
        }
    }
    fn measured_plan_format(&self) -> Option<Format> {
        Some(Format::PostgresJson)
    }
    async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
        Ok(Box::new(Session(self.0.clone())))
    }
}
#[async_trait]
impl CancelHandle for Cancel {
    async fn cancel(&self) -> Result<()> {
        if self.0.reply != Reply::Deaf {
            self.0.stop.notify_one();
        }
        Ok(())
    }
}
#[async_trait]
impl Connection for Session {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Cancel(self.0.clone()))
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        self.0.ran.lock().unwrap().push(sql.into());
        if !sql.contains("ANALYZE") {
            return Ok(Box::new(Cursor));
        }
        match self.0.reply {
            Reply::Plan => {}
            Reply::Refuse => return Err(DriverError::new(ErrorKind::Query, "refused")),
            Reply::Wait | Reply::Deaf => {
                *self.0.running.lock().unwrap() = true;
                self.0.stop.notified().await;
                *self.0.running.lock().unwrap() = false;
            }
        }
        Ok(Box::new(Cursor))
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
#[async_trait]
impl ResultCursor for Cursor {
    fn columns(&self) -> &[Column] {
        &[]
    }
    async fn fetch_page_bounded(&mut self, _: PageSize, _: usize) -> Result<ResultPage> {
        Ok(ResultPage {
            index: 0,
            rows: vec![vec![Value::Text(PARALLEL.into())]],
            has_more: false,
        })
    }
    async fn load_value(&mut self, _: Handle) -> Result<Value> {
        Err(DriverError::new(ErrorKind::Unsupported, "no values"))
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary::default()
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

struct Bench {
    engine: Engine,
    server: Arc<Server>,
    connection: ConnectionId,
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Bench {
    fn new(reply: Reply) -> Self {
        let server = Arc::new(Server {
            reply,
            ran: Mutex::default(),
            running: Mutex::default(),
            stop: Notify::new(),
        });
        let config = EngineConfig {
            cancellation_grace: Duration::from_millis(200),
            ..Default::default()
        };
        let mut engine = Engine::new(config, vec![Arc::new(Fake(server.clone()))]).unwrap();
        let connection = engine
            .connect(
                "postgres",
                ConnectionOptions::Sqlite {
                    path: ":memory:".into(),
                    read_only: false,
                },
            )
            .unwrap();
        let mut bench = Self {
            engine,
            server,
            connection,
        };
        bench.until(|event| matches!(event, Event::Connected { .. }));
        bench
    }

    fn until(&mut self, done: impl Fn(&Event) -> bool) -> Event {
        let mut found = None;
        wait_for("event", || {
            found = self.engine.try_event().filter(|event| done(event));
            found.is_some()
        });
        found.unwrap()
    }

    fn measure(
        &mut self,
        statement: &str,
        safety: SafetyLevel,
        confirmed: bool,
        timeout: Option<Duration>,
        token: u64,
    ) -> std::result::Result<(), String> {
        let request = MeasureRequest {
            statement,
            dialect: SqlDialect::Standard,
            safety,
        };
        self.engine
            .measure_plan(self.connection, &request, confirmed, timeout, token)
    }

    fn outcome(&mut self) -> std::result::Result<PlanReport, DriverError> {
        match self.until(|event| {
            matches!(
                event,
                Event::ExplainReady { .. } | Event::ExplainFailed { .. }
            )
        }) {
            Event::ExplainReady { plan, .. } => Ok(plan),
            Event::ExplainFailed { error, .. } => Err(error),
            event => panic!("{event:?}"),
        }
    }

    fn started(&self) {
        wait_for("the statement starts", || {
            *self.server.running.lock().unwrap()
        });
    }

    fn ran(&self) -> Vec<String> {
        self.server.ran.lock().unwrap().clone()
    }
}

const READ: &str = "SELECT * FROM t";
const WRITES: [&str; 9] = [
    "DELETE FROM t",
    "UPDATE t SET a = 1",
    "INSERT INTO t VALUES (1)",
    "DROP TABLE t",
    "WITH gone AS (DELETE FROM t RETURNING *) SELECT * FROM gone",
    "SELECT * INTO u FROM t",
    "SELECT 1; DELETE FROM t",
    "EXPLAIN ANALYZE DELETE FROM t",
    "CALL change_data()",
];

#[test]
fn no_level_or_consent_makes_a_write_run() {
    let mut bench = Bench::new(Reply::Plan);
    for safety in SafetyLevel::ALL {
        for confirmed in [false, true] {
            for write in WRITES {
                let refused = bench.measure(write, safety, confirmed, None, 1);
                assert!(refused.is_err(), "{safety:?} {confirmed} {write}");
            }
        }
    }
    bench
        .measure(READ, SafetyLevel::Silent, false, None, 2)
        .unwrap();
    bench.outcome().unwrap();
    assert_eq!(
        bench.ran(),
        ["EXPLAIN (ANALYZE, FORMAT JSON) SELECT * FROM t"]
    );
}

#[test]
fn a_read_runs_only_with_the_consent_of_its_level() {
    for safety in SafetyLevel::ALL {
        for confirmed in [false, true] {
            let mut bench = Bench::new(Reply::Plan);
            let asked = bench.measure(READ, safety, confirmed, None, 1);
            let allowed = safety != SafetyLevel::ConfirmAll || confirmed;
            assert_eq!(asked.is_ok(), allowed, "{safety:?} {confirmed}");
            if allowed {
                bench.outcome().unwrap();
            }
            assert_eq!(bench.ran().len(), usize::from(allowed));
        }
    }
}

#[test]
fn the_offer_says_what_the_engine_will_do() {
    let bench = Bench::new(Reply::Plan);
    let offer = |statement, safety| {
        bench.engine.measure_offer(
            bench.connection,
            &MeasureRequest {
                statement,
                dialect: SqlDialect::Standard,
                safety,
            },
        )
    };
    assert_eq!(offer(READ, SafetyLevel::Silent).gate, ExecutionGate::Run);
    assert_eq!(offer(READ, SafetyLevel::ReadOnly).gate, ExecutionGate::Run);
    assert_eq!(
        offer(READ, SafetyLevel::ConfirmAll).gate,
        ExecutionGate::Confirm
    );
    for write in WRITES {
        let offer = offer(write, SafetyLevel::Silent);
        assert_eq!(offer.gate, ExecutionGate::Reject, "{write}");
        assert!(offer.note.starts_with("Timings need"), "{write}");
    }
}

#[test]
fn a_refused_measure_is_a_failure() {
    let mut bench = Bench::new(Reply::Refuse);
    bench
        .measure(READ, SafetyLevel::Silent, false, None, 1)
        .unwrap();
    assert_eq!(bench.outcome().unwrap_err().message, "refused");
}

#[test]
fn a_stopped_measure_never_returns_a_plan_and_frees_the_connection() {
    let mut bench = Bench::new(Reply::Wait);
    bench
        .measure(READ, SafetyLevel::Silent, false, None, 5)
        .unwrap();
    bench.started();
    assert!(!bench.engine.stop_plan(bench.connection, 4));
    assert!(*bench.server.running.lock().unwrap());
    assert!(bench.engine.stop_plan(bench.connection, 5));
    assert_eq!(bench.outcome().unwrap_err().kind, ErrorKind::Cancelled);
    assert!(!*bench.server.running.lock().unwrap());
    bench
        .engine
        .explain(bench.connection, GridEditDriver::Postgres, READ, 6)
        .unwrap();
    bench.outcome().unwrap();
}

#[test]
fn a_measure_that_is_stopped_before_it_starts_never_runs() {
    let mut bench = Bench::new(Reply::Wait);
    bench
        .measure(READ, SafetyLevel::Silent, false, None, 1)
        .unwrap();
    bench.started();
    bench
        .measure(READ, SafetyLevel::Silent, false, None, 2)
        .unwrap();
    assert!(bench.engine.stop_plan(bench.connection, 2));
    bench.server.stop.notify_one();
    bench.outcome().unwrap();
    assert_eq!(bench.outcome().unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(bench.ran().len(), 1);
}

#[test]
fn a_measure_ends_at_the_query_timeout() {
    let mut bench = Bench::new(Reply::Wait);
    let limit = Some(Duration::from_millis(30));
    bench
        .measure(READ, SafetyLevel::Silent, false, limit, 1)
        .unwrap();
    assert_eq!(bench.outcome().unwrap_err().kind, ErrorKind::Timeout);
}

#[test]
fn a_server_that_ignores_the_stop_loses_the_connection() {
    let mut bench = Bench::new(Reply::Deaf);
    bench
        .measure(READ, SafetyLevel::Silent, false, None, 1)
        .unwrap();
    bench.started();
    assert!(bench.engine.stop_plan(bench.connection, 1));
    let event = bench.until(|event| {
        matches!(
            event,
            Event::ExplainReady { .. } | Event::ExplainFailed { .. } | Event::Disconnected { .. }
        )
    });
    assert!(!matches!(event, Event::ExplainReady { .. }), "{event:?}");
    if !matches!(event, Event::Disconnected { .. }) {
        bench.until(|event| matches!(event, Event::Disconnected { .. }));
    }
}
