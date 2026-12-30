use crate::error::from_oracle;
use crate::explain::{PlanRow, explained_text, plan_row};
use crate::session::{Guard, blocking, interrupted};
use choscordb_driver_api::{
    CancelSignal, DriverError, ErrorKind, MeasuredStep, MeasuredSteps, Result, StepMeasurement,
    Value,
};
use std::{collections::HashMap, sync::Arc};

const NEEDS_VIEWS: &str = "Step timings need read access to the Oracle performance views. Ask an administrator for the SELECT_CATALOG_ROLE role.";
const PARALLEL: &str = "Oracle does not time the steps that parallel processes run.";
const ACCESS_SQL: &str = "SELECT (SELECT value FROM v$parameter WHERE name = 'statistics_level'), (SELECT COUNT(*) FROM v$session WHERE 1 = 0), (SELECT COUNT(*) FROM v$sql_plan_statistics_all WHERE 1 = 0) FROM dual";
const LAST_SQL: &str = "SELECT prev_sql_id, prev_child_number FROM v$session WHERE sid = SYS_CONTEXT('USERENV', 'SID')";
const STEPS_SQL: &str = "SELECT id, last_starts, last_output_rows, last_elapsed_time, depth, operation, options, object_owner, object_name, TO_CHAR(cost), TO_CHAR(cardinality), access_predicates, filter_predicates FROM v$sql_plan_statistics_all WHERE sql_id = :1 AND child_number = :2 ORDER BY id";
const SHAPE_SQL: &str = "SELECT other_xml FROM v$sql_plan_statistics_all WHERE sql_id = :1 AND child_number = :2 AND other_xml IS NOT NULL";
const NO_VIEW: i32 = 942;
const NO_PRIVILEGE: i32 = 1031;

struct Counters {
    id: i64,
    starts: Option<f64>,
    rows: Option<f64>,
    microseconds: Option<f64>,
    plan: PlanRow,
}

enum Fault {
    Oracle(oracle::Error),
    Told(DriverError),
}

impl From<oracle::Error> for Fault {
    fn from(error: oracle::Error) -> Self {
        Self::Oracle(error)
    }
}

fn unreadable() -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        "Oracle returned a query plan that ChoscorDB cannot read",
    )
}

fn depths(shape: &str) -> Result<HashMap<i64, Option<i64>>> {
    let document = roxmltree::Document::parse(shape).map_err(|_| unreadable())?;
    let number = |node: &roxmltree::Node, name: &str| node.attribute(name)?.parse::<i64>().ok();
    Ok(document
        .descendants()
        .filter(|node| {
            node.has_tag_name("row")
                && node
                    .parent()
                    .is_some_and(|parent| parent.has_tag_name("display_map"))
        })
        .filter_map(|row| {
            let shown = number(&row, "skp") != Some(1);
            Some((number(&row, "op")?, number(&row, "dep").filter(|_| shown)))
        })
        .collect())
}

fn steps(counters: Vec<Counters>, depths: &HashMap<i64, Option<i64>>) -> Result<MeasuredSteps> {
    let parallel = counters.iter().any(|step| {
        step.plan
            .1
            .as_ref()
            .is_some_and(|name| name.starts_with("PX "))
    });
    let steps: Vec<_> = counters
        .into_iter()
        .filter_map(|step| {
            let depth = match depths.get(&step.id) {
                Some(depth) => Some((*depth)?),
                None => step.plan.0,
            };
            let mut plan = plan_row(step.plan);
            if let (Some(cell), Some(depth)) = (plan.first_mut(), depth) {
                *cell = Value::Integer(depth);
            }
            let starts = step.starts.unwrap_or_default();
            let hidden = parallel && starts == 0.0;
            Some(MeasuredStep {
                plan,
                measurement: (!hidden).then(|| StepMeasurement {
                    with_children_ms: step.microseconds.map(|time| time / 1000.0),
                    rows: step.rows,
                    loops: starts,
                    ..StepMeasurement::default()
                }),
            })
        })
        .collect();
    if steps.is_empty() {
        return Err(DriverError::new(
            ErrorKind::Query,
            "Oracle kept no timings for this statement.",
        ));
    }
    Ok(MeasuredSteps {
        steps,
        total_ms: None,
        note: if parallel { PARALLEL } else { "" },
    })
}

fn run(conn: &oracle::Connection, text: &str) -> oracle::Result<()> {
    let mut statement = conn.statement(text).build()?;
    for row in statement.query(&[])? {
        row?;
    }
    Ok(())
}

fn read(conn: &oracle::Connection) -> std::result::Result<MeasuredSteps, Fault> {
    let (sql_id, child) = conn.query_row_as::<(Option<String>, Option<i64>)>(LAST_SQL, &[])?;
    let shape = conn
        .query_as::<Option<String>>(SHAPE_SQL, &[&sql_id, &child])?
        .collect::<oracle::Result<Vec<_>>>()?;
    let depths = match shape.into_iter().flatten().next() {
        Some(shape) => depths(&shape).map_err(Fault::Told)?,
        None => HashMap::new(),
    };
    let mut counters = Vec::new();
    for row in conn.query(STEPS_SQL, &[&sql_id, &child])? {
        let row = row?;
        counters.push(Counters {
            id: row.get(0)?,
            starts: row.get(1)?,
            rows: row.get(2)?,
            microseconds: row.get(3)?,
            plan: (
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
                row.get(9)?,
                row.get(10)?,
                row.get(11)?,
                row.get(12)?,
            ),
        });
    }
    steps(counters, &depths).map_err(Fault::Told)
}

fn allowed(error: oracle::Error) -> Fault {
    match error.oci_code() {
        Some(NO_VIEW | NO_PRIVILEGE) => {
            Fault::Told(DriverError::new(ErrorKind::Unsupported, NEEDS_VIEWS))
        }
        _ => Fault::Oracle(error),
    }
}

fn level(name: Option<&str>) -> &'static str {
    match name {
        Some("ALL") => "ALL",
        Some("BASIC") => "BASIC",
        _ => "TYPICAL",
    }
}

fn plan(conn: &oracle::Connection, text: &str) -> std::result::Result<MeasuredSteps, Fault> {
    let (before, _, _) = conn
        .query_row_as::<(Option<String>, i64, i64)>(ACCESS_SQL, &[])
        .map_err(allowed)?;
    let set = |level: &str| {
        conn.execute(
            &format!("ALTER SESSION SET statistics_level = {level}"),
            &[],
        )
        .map(drop)
    };
    set("ALL")?;
    let plan = run(conn, text)
        .map_err(Fault::from)
        .and_then(|()| read(conn));
    set(level(before.as_deref()))?;
    plan
}

pub(crate) async fn measure(
    conn: &Arc<oracle::Connection>,
    cancel: &CancelSignal,
    statement: &str,
) -> Result<MeasuredSteps> {
    let text = explained_text(statement)?.to_owned();
    let guard = Guard {
        cancel: Some(cancel),
        deadline: None,
    };
    let (outcome, interrupt) = blocking(conn, guard, move |conn| plan(conn, &text)).await?;
    outcome.map_err(|fault| match (fault, interrupt) {
        (Fault::Oracle(error), Some(interrupt)) if crate::error::is_cancel(&error) => {
            interrupted(interrupt)
        }
        (Fault::Oracle(error), _) => from_oracle(error),
        (Fault::Told(error), _) => error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(id: i64, name: &str, starts: f64) -> Counters {
        Counters {
            id,
            starts: Some(starts),
            rows: Some(3.0),
            microseconds: Some(1500.0),
            plan: (
                Some(id),
                Some(name.into()),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ),
        }
    }

    #[test]
    fn steps_that_an_adaptive_plan_skipped_are_left_out() {
        let shape = r#"<other_xml><display_map>
            <row op="1" dis="1" par="0" prt="0" dep="1" skp="0"/>
            <row op="2" dis="1" par="0" prt="0" dep="1" skp="1"/>
            <row op="3" dis="2" par="1" prt="0" dep="2" skp="0"/></display_map></other_xml>"#;
        let plan = steps(
            vec![
                counters(0, "SELECT STATEMENT", 1.0),
                counters(1, "HASH JOIN", 1.0),
                counters(2, "NESTED LOOPS", 0.0),
                counters(3, "TABLE ACCESS", 0.0),
            ],
            &depths(shape).unwrap(),
        )
        .unwrap();
        let shown: Vec<_> = plan.steps.iter().map(|step| &step.plan[..2]).collect();
        let row = |depth, name: &str| [Value::Integer(depth), Value::Text(name.into())];
        assert_eq!(
            shown,
            [
                &row(0, "SELECT STATEMENT")[..],
                &row(1, "HASH JOIN")[..],
                &row(2, "TABLE ACCESS")[..],
            ]
        );
        let last = plan.steps[2].measurement.as_ref().unwrap();
        assert_eq!((last.loops, last.with_children_ms), (0.0, Some(1.5)));
        assert_eq!(plan.note, "");
    }

    #[test]
    fn steps_of_parallel_processes_have_no_time_instead_of_a_wrong_one() {
        let plan = steps(
            vec![
                counters(0, "SELECT STATEMENT", 1.0),
                counters(1, "PX COORDINATOR", 1.0),
                counters(2, "TABLE ACCESS", 0.0),
            ],
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(plan.steps[2].measurement, None);
        assert_eq!(plan.note, PARALLEL);
    }

    #[test]
    fn missing_or_unreadable_timings_are_typed_failures() {
        assert!(steps(vec![], &HashMap::new()).is_err());
        assert!(depths("<other_xml>").is_err());
    }
}
