use crate::normalize;
use choscordb_driver_api::{
    DriverError, ErrorKind, MeasuredStep, MeasuredSteps, Result, StepMeasurement, Value,
};
use choscordb_sqlite_counters::{StatementCounters, StepCounters};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const SLOWER: &str = "SQLite runs slower while it measures.";
const OTHER_WORK: &str = "Expressions and other work outside the steps below";

fn row(depth: i64, operation: &str, estimate: Option<f64>, detail: Value) -> Vec<Value> {
    vec![
        Value::Integer(depth),
        Value::Text(operation.to_owned()),
        Value::Text(String::new()),
        Value::Null,
        estimate.map_or(Value::Null, |rows| Value::Integer(rows.round() as i64)),
        detail,
    ]
}

fn steps(counters: StatementCounters) -> MeasuredSteps {
    let total_ms = counters.elapsed.as_secs_f64() * 1000.0;
    let time = |cycles: i64| {
        (counters.cycles > 0).then(|| total_ms * cycles as f64 / counters.cycles as f64)
    };
    let mut depths: HashMap<i32, i64> = HashMap::new();
    let mut measured = vec![MeasuredStep {
        plan: row(0, "Statement", None, Value::Text(OTHER_WORK.into())),
        measurement: Some(StepMeasurement {
            with_children_ms: time(counters.cycles),
            loops: 1.0,
            ..StepMeasurement::default()
        }),
    }];
    measured.extend(counters.steps.into_iter().map(|step: StepCounters| {
        let depth = depths.get(&step.parent).map_or(1, |depth| depth + 1);
        depths.insert(step.id, depth);
        MeasuredStep {
            plan: row(depth, &step.text, step.estimated_rows, Value::Null),
            measurement: Some(StepMeasurement {
                with_children_ms: step.cycles.and_then(time),
                rows: step.rows.map(|rows| rows as f64),
                loops: step.loops.map_or(1.0, |loops| loops as f64),
                ..StepMeasurement::default()
            }),
        }
    }));
    MeasuredSteps {
        steps: measured,
        total_ms: Some(total_ms),
        note: SLOWER,
    }
}

pub(crate) fn measure(
    db: &rusqlite::Connection,
    sql: &str,
    cancelled: &AtomicBool,
) -> Result<MeasuredSteps> {
    if cancelled.load(Ordering::Acquire) {
        return Err(DriverError::new(ErrorKind::Cancelled, "Query cancelled"));
    }
    choscordb_sqlite_counters::measure(db, sql)
        .map(steps)
        .map_err(normalize)
}
