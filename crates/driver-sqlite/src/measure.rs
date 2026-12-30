use crate::normalize;
use choscordb_driver_api::{
    DriverError, ErrorKind, MeasuredStep, MeasuredSteps, Result, StepMeasurement, Value,
};
use choscordb_sqlite_counters::StatementCounters;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const SLOWER: &str = "SQLite runs slower while it measures.";
const OTHER_WORK: &str = "Expressions and other work";

fn row(depth: i64, operation: &str, estimate: Option<f64>) -> Vec<Value> {
    vec![
        Value::Integer(depth),
        Value::Text(operation.to_owned()),
        Value::Text(String::new()),
        Value::Null,
        estimate.map_or(Value::Null, |rows| Value::Integer(rows.round() as i64)),
        Value::Null,
    ]
}

fn steps(counters: StatementCounters) -> MeasuredSteps {
    let total_ms = counters.elapsed.as_secs_f64() * 1000.0;
    let time = |cycles: i64| {
        (counters.cycles > 0).then(|| total_ms * cycles as f64 / counters.cycles as f64)
    };
    let mut depths: HashMap<i32, i64> = HashMap::new();
    let mut other = counters.cycles;
    let mut measured = Vec::with_capacity(counters.steps.len() + 1);
    for step in counters.steps {
        let depth = depths.get(&step.parent).map_or(0, |depth| depth + 1);
        depths.insert(step.id, depth);
        if depth == 0 {
            other = other.saturating_sub(step.cycles.unwrap_or_default());
        }
        measured.push(MeasuredStep {
            plan: row(depth, &step.text, step.estimated_rows),
            measurement: Some(StepMeasurement {
                with_children_ms: step.cycles.and_then(time),
                rows: step.rows.map(|rows| rows as f64),
                loops: step.loops.map_or(1.0, |loops| loops as f64),
                ..StepMeasurement::default()
            }),
        });
    }
    measured.push(MeasuredStep {
        plan: row(0, OTHER_WORK, None),
        measurement: Some(StepMeasurement {
            own_ms: time(other.max(0)),
            loops: 1.0,
            ..StepMeasurement::default()
        }),
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_sqlite_counters::StepCounters;
    use std::time::Duration;

    #[test]
    fn the_time_outside_the_steps_is_its_own_step() {
        let step = |id, parent, cycles| StepCounters {
            id,
            parent,
            text: format!("step {id}"),
            estimated_rows: None,
            loops: Some(1),
            rows: Some(4),
            cycles: Some(cycles),
        };
        let plan = steps(StatementCounters {
            steps: vec![step(2, 0, 500), step(5, 2, 300), step(9, 0, 100)],
            cycles: 1000,
            elapsed: Duration::from_millis(10),
        });
        let depths: Vec<_> = plan.steps.iter().map(|step| step.plan[0].clone()).collect();
        assert_eq!(depths, [0, 1, 0, 0].map(Value::Integer));
        let time = |index: usize| {
            let measured = plan.steps[index].measurement.clone().unwrap();
            measured.own_ms.or(measured.with_children_ms)
        };
        assert_eq!(
            [time(0), time(1), time(2), time(3)],
            [Some(5.0), Some(3.0), Some(1.0), Some(4.0)]
        );
        assert_eq!(plan.total_ms, Some(10.0));
    }
}
