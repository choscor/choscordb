use crate::error::unreadable;
use crate::explain::{IndexUse, one_statement, step_row};
use crate::session::{Client, Texts};
use choscordb_driver_api::{
    DriverError, ErrorKind, MeasuredStep, MeasuredSteps, Result, StepMeasurement,
};

const FIRST_VERSION: (u32, u32) = (26, 7);
const INDENT: usize = 2;
const OVERLAP: &str = "ClickHouse runs steps at the same time and rounds row counts above 1000.";

struct Line<'a> {
    indent: usize,
    text: &'a str,
}

fn line(text: &str) -> Line<'_> {
    let trimmed = text.trim_start_matches(' ');
    Line {
        indent: text.len() - trimmed.len(),
        text: trimmed,
    }
}

fn scaled(text: &str, units: &[(&str, f64)]) -> Option<f64> {
    let mut words = text.split_whitespace();
    let number = words.next()?.parse::<f64>().ok()?;
    let unit = words.next().unwrap_or_default();
    let scale = units.iter().find(|(name, _)| *name == unit);
    Some(number * scale.map_or(1.0, |(_, scale)| *scale))
}

fn milliseconds(text: &str) -> Option<f64> {
    let units = [("ns", 1e-6), ("us", 1e-3), ("ms", 1.0), ("s", 1e3)];
    let unit = text.split_whitespace().nth(1)?;
    units
        .iter()
        .any(|(name, _)| *name == unit)
        .then(|| scaled(text, &units))?
}

fn count(text: &str) -> Option<f64> {
    let units = [
        ("thousand", 1e3),
        ("million", 1e6),
        ("billion", 1e9),
        ("trillion", 1e12),
        ("quadrillion", 1e15),
    ];
    scaled(text, &units).map(f64::round)
}

fn step_time(line: &str) -> Option<f64> {
    let time = if line.starts_with("Stage (") {
        line.split_once("): ")?.1
    } else {
        line
    };
    milliseconds(time.strip_prefix("time ")?)
}

fn rows_out(line: &str) -> Option<f64> {
    count(line.strip_prefix("rows ")?.split_once("\u{2192} ")?.1)
}

fn describes_step(line: &Line, indent: usize) -> bool {
    line.indent == indent
        && line
            .text
            .split('(')
            .next()
            .is_some_and(|name| name.contains(": "))
}

fn index_texts(lines: &[Line], indent: usize) -> Vec<String> {
    let mut found: Vec<IndexUse> = Vec::new();
    let listed = lines
        .iter()
        .skip_while(|line| line.indent != indent || line.text != "Indexes:")
        .skip(1)
        .take_while(|line| line.indent > indent);
    for line in listed {
        if line.indent == indent + INDENT && !line.text.contains(": ") {
            found.push(IndexUse {
                kind: line.text,
                ..IndexUse::default()
            });
        } else if let Some(index) = found.last_mut()
            && let Some((name, value)) = line.text.split_once(": ")
        {
            match name {
                "Name" => index.name = Some(value),
                "Condition" => index.condition = Some(value),
                "Granules" => {
                    index.granules = value.split_once('/').and_then(|(selected, initial)| {
                        Some((selected.parse().ok()?, initial.parse().ok()?))
                    });
                }
                _ => {}
            }
        }
    }
    found.iter().map(IndexUse::text).collect()
}

fn read_plan(lines: &[&str]) -> Option<MeasuredSteps> {
    let start = lines.iter().position(|line| line.is_empty())?;
    let (summary, tree) = lines.split_at(start);
    let total_ms = summary
        .iter()
        .find_map(|line| milliseconds(line.trim().strip_prefix("Time:")?));
    let tree: Vec<_> = tree
        .iter()
        .filter(|line| !line.is_empty())
        .map(|text| line(text))
        .collect();
    let mut steps = Vec::new();
    let mut left = tree.as_slice();
    while let Some((node, below)) = left.split_first() {
        let size = below
            .iter()
            .position(|line| line.indent == node.indent && line.text.starts_with("I/O: "))?;
        let (about, below) = below.split_at(size);
        let (flow, below) = below.split_first()?;
        let described = below
            .iter()
            .take_while(|line| describes_step(line, node.indent))
            .count();
        let below = below.get(described..)?;
        let times: Vec<f64> = below
            .iter()
            .map_while(|line| step_time(line.text))
            .collect();
        let (operation, description) = node
            .text
            .split_once(' ')
            .and_then(|(name, rest)| Some((name, rest.strip_prefix('(')?.strip_suffix(')')?)))
            .unwrap_or((node.text, ""));
        let rows = flow.text.strip_prefix("I/O: ").and_then(rows_out);
        let ran = !times.is_empty() || rows.is_some_and(|rows| rows > 0.0);
        steps.push(MeasuredStep {
            plan: step_row(
                node.indent / INDENT,
                operation,
                description,
                index_texts(about, node.indent),
            ),
            measurement: ran.then(|| StepMeasurement {
                own_ms: (!times.is_empty()).then(|| times.iter().sum()),
                rows,
                loops: 1.0,
                ..StepMeasurement::default()
            }),
        });
        left = below.get(times.len()..)?;
    }
    (!steps.is_empty()).then_some(MeasuredSteps {
        steps,
        total_ms,
        note: OVERLAP,
    })
}

fn can_measure(version: &str) -> bool {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) >= FIRST_VERSION,
        _ => false,
    }
}

fn only(row: Texts) -> String {
    row.into_iter().next().flatten().unwrap_or_default()
}

pub(crate) async fn measure(client: &mut Client, statement: &str) -> Result<MeasuredSteps> {
    let sql = one_statement(statement)?;
    let version = client
        .first("SELECT version()")
        .await?
        .map(only)
        .unwrap_or_default();
    if !can_measure(&version) {
        let (major, minor) = FIRST_VERSION;
        return Err(DriverError::new(
            ErrorKind::Unsupported,
            format!(
                "Step timings need ClickHouse {major}.{minor} or newer. This server runs {version}."
            ),
        ));
    }
    let lines: Vec<String> = client
        .rows(format!(
            "EXPLAIN ANALYZE pretty = 0, compact = 0, actions = 0, indexes = 1, description = 1 {sql}"
        ))
        .await?
        .into_iter()
        .map(only)
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    read_plan(&lines).ok_or_else(|| unreadable("a query plan"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::Value;

    const PLAN: &str = "Query summary:
  Time:        65.42 ms (planning 6.79 ms \u{b7} execution 58.64 ms)

Union
I/O: rows 0 \u{2192} 0
  Aggregating (By city)
  I/O: rows 975.10 thousand \u{2192} 2 (0.00%) \u{b7} 19.50 MB \u{2192} 40 B
    Stage (partial aggregation): time 7.50 ms (12.9%) \u{b7} parallelism 1.63/4
    Stage (final aggregation): time 500.00 us (0.0%) \u{b7} parallelism 0.99/1
    ReadFromMergeTree (default.orders)
    Indexes:
      PrimaryKey
        Keys:
          id
        Condition: (id in [5001, +Inf))
        Parts: 1/1
        Granules: 12/123
      Ranges: 1
    I/O: rows 0 \u{2192} 975.10 thousand \u{b7} 0 B \u{2192} 11.70 MB
      time 1.50 s (88.0%) \u{b7} parallelism 3.27/4";

    #[test]
    fn the_text_becomes_steps_with_their_own_time() {
        let lines: Vec<_> = PLAN.lines().collect();
        let plan = read_plan(&lines).unwrap();
        assert_eq!(plan.total_ms, Some(65.42));
        let [union, aggregate, read] = plan.steps.as_slice() else {
            panic!("{plan:?}")
        };
        assert_eq!(union.measurement, None);
        let measured = |own_ms, rows| {
            Some(StepMeasurement {
                own_ms: Some(own_ms),
                rows: Some(rows),
                loops: 1.0,
                ..StepMeasurement::default()
            })
        };
        assert_eq!(aggregate.measurement, measured(8.0, 2.0));
        assert_eq!(aggregate.plan[5], Value::Text("By city".into()));
        assert_eq!(read.measurement, measured(1500.0, 975_100.0));
        assert_eq!(read.plan[0], Value::Integer(2));
        assert_eq!(read.plan[2], Value::Text("default.orders".into()));
        assert_eq!(
            read.plan[5],
            Value::Text("PrimaryKey (id in [5001, +Inf)): 12 of 123 granules".into())
        );
    }

    #[test]
    fn more_lines_about_a_step_are_not_steps() {
        let text = "Query summary:
  Time:        1.41 ms (planning 675.75 us \u{b7} execution 731.17 us)
  Execution:   in steps 16.50 us (2.26%) \u{b7} idle 712.39 us (97.43%)

Union
I/O: rows 0 \u{2192} 0
Time: step 0.00 ns (0.00%) \u{b7} branch 16.50 us (2.26%)
Concurrency: step Unknown \u{b7} branch 1.00/2
  Limit (preliminary LIMIT)
  I/O: rows 3 \u{2192} 3 \u{b7} 36 B \u{2192} 36 B
  Time: step 0.00 ns (0.00%) \u{b7} branch 15.08 ms (89.90%)
  Aggregating
  Memory: bytes 2.70 KB
  I/O: rows 3.00 million \u{2192} 3 (0.00%) \u{b7} 3.00 MB \u{2192} 27 B
  Time: step 3.29 ms (42.68%) \u{b7} branch 6.48 ms (83.94%)
  Concurrency: step 1.00/4 \u{b7} branch 1.00/4
    Stage (partial aggregation): time 3.25 ms (42.12%) \u{b7} parallelism 1.00/1
    Stage (final aggregation): time 50.00 us (0.63%) \u{b7} parallelism 1.00/1
    ReadFromSystemNumbers
    I/O: rows 0 \u{2192} 3.00 million \u{b7} 0 B \u{2192} 24.00 MB
    Time: step 709.96 us (9.20%) \u{b7} branch 709.96 us (9.20%)
      time 0.75 ms (9.24%) \u{b7} parallelism 0.99/1";
        let lines: Vec<_> = text.lines().collect();
        let plan = read_plan(&lines).unwrap();
        let shown: Vec<_> = plan
            .steps
            .iter()
            .map(|step| {
                let measured = step.measurement.as_ref();
                (
                    step.plan[1].clone(),
                    measured.and_then(|step| step.own_ms),
                    measured.and_then(|step| step.rows),
                )
            })
            .collect();
        let name = |name: &str| Value::Text(name.into());
        assert_eq!(
            shown,
            [
                (name("Union"), None, None),
                (name("Limit"), None, Some(3.0)),
                (name("Aggregating"), Some(3.3), Some(3.0)),
                (name("ReadFromSystemNumbers"), Some(0.75), Some(3e6)),
            ]
        );
    }

    #[test]
    fn text_without_the_expected_lines_is_not_a_plan() {
        for text in ["", "Query summary:", "\n\nUnion", "\n\nUnion\nOther: 1"] {
            let lines: Vec<_> = text.lines().collect();
            assert_eq!(read_plan(&lines), None, "{text:?}");
        }
    }

    #[test]
    fn only_new_servers_can_measure() {
        for (version, expected) in [
            ("26.7.1.2", true),
            ("26.8.81", true),
            ("27.1", true),
            ("26.6.9", false),
            ("25.12.1", false),
            ("", false),
        ] {
            assert_eq!(can_measure(version), expected, "{version}");
        }
    }
}
