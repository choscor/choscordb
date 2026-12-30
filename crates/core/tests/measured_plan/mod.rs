use choscordb_core::{Engine, Event, MeasureRequest, PlanReport, SafetyLevel};
use choscordb_driver_api::{ConnectionId, DriverError, ErrorKind};
use choscordb_sql_language::SqlDialect;
use std::time::{Duration, Instant};

fn answer(engine: &mut Engine) -> Result<PlanReport, DriverError> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match engine.try_event() {
            Some(Event::ExplainReady { plan, .. }) => return Ok(plan),
            Some(Event::ExplainFailed { error, .. }) => return Err(error),
            Some(Event::Disconnected { .. }) => panic!("the connection closed"),
            _ => assert!(Instant::now() < deadline, "timed out waiting for a plan"),
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn plan_of(engine: &mut Engine) -> PlanReport {
    answer(engine).unwrap_or_else(|error| panic!("{:?}: {}", error.kind, error.message))
}

fn start(
    engine: &mut Engine,
    connection: ConnectionId,
    dialect: SqlDialect,
    statement: &str,
    token: u64,
) {
    let request = MeasureRequest {
        statement,
        dialect,
        safety: SafetyLevel::Silent,
    };
    engine
        .measure_plan(connection, &request, false, None, token)
        .unwrap();
}

pub fn times_each_step_and_a_stop_keeps_the_connection(
    engine: &mut Engine,
    connection: ConnectionId,
    dialect: SqlDialect,
    (quick, slow): (&str, &str),
) -> PlanReport {
    start(engine, connection, dialect, quick, 1);
    let plan = plan_of(engine);
    assert!(plan.summary.contains(" Ran in "), "{plan:?}");
    let timed = plan.nodes.iter().filter_map(|node| node.timing.as_ref());
    assert!(
        timed.clone().any(|timing| !timing.time.is_empty()),
        "{plan:?}"
    );
    assert!(timed.clone().any(|timing| timing.rows == "3"), "{plan:?}");

    start(engine, connection, dialect, slow, 2);
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(700));
    assert!(engine.stop_plan(connection, 2));
    let error = answer(engine).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled, "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(8));

    start(engine, connection, dialect, quick, 3);
    plan_of(engine);
    plan
}
