use crate::explain::{PlanNode, Step, UNREADABLE, push_measured};
use choscordb_driver_api::StepMeasurement;

const INDENT: usize = 4;
const NEVER: &str = "(never executed)";

struct Line<'a> {
    label: &'a str,
    cost: String,
    rows: String,
    raw: Option<StepMeasurement>,
}

fn group<'a>(text: &'a str, open: &str) -> Option<(&'a str, &'a str)> {
    let start = text.rfind(open)?;
    let inner = text.get(start + open.len()..)?;
    let end = inner.find(')')?;
    Some((text.get(..start)?, inner.get(..end)?))
}

fn field<'a>(group: &'a str, name: &str) -> Option<&'a str> {
    group
        .split_ascii_whitespace()
        .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
}

fn number(group: &str, name: &str) -> Option<f64> {
    field(group, name)?.parse().ok()
}

fn timing(actual: &str) -> Option<StepMeasurement> {
    let loops = number(actual, "loops")?;
    let last = field(actual, "time").and_then(|time| time.split_once("..")?.1.parse::<f64>().ok());
    Some(StepMeasurement {
        with_children_ms: last.map(|last| last * loops),
        rows: number(actual, "rows").map(|rows| rows * loops),
        loops,
        ..StepMeasurement::default()
    })
}

fn line(text: &str) -> Line<'_> {
    let text = text.trim_end();
    let (text, raw) = match text.strip_suffix(NEVER) {
        Some(rest) => (rest, Some(StepMeasurement::default())),
        None => match group(text, "(actual ") {
            Some((rest, actual)) => (rest, timing(actual)),
            None => (text, None),
        },
    };
    let (label, cost, rows) = match group(text, "(cost=") {
        Some((rest, estimate)) => {
            let cost = estimate.split_ascii_whitespace().next().unwrap_or_default();
            (
                rest,
                cost.to_owned(),
                field(estimate, "rows").unwrap_or_default().to_owned(),
            )
        }
        None => (text, String::new(), String::new()),
    };
    Line {
        label: label.trim(),
        cost,
        rows,
        raw,
    }
}

fn split_label(label: &str) -> (String, String, String) {
    if let Some((operation, detail)) = label.split_once(": ")
        && !operation.contains(['(', '`', '\''])
    {
        return (operation.to_owned(), String::new(), detail.to_owned());
    }
    let Some((operation, rest)) = label.split_once(" on ") else {
        return (label.to_owned(), String::new(), String::new());
    };
    let (table, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    match rest.strip_prefix("using ") {
        Some(rest) => {
            let (index, detail) = rest.split_once(' ').unwrap_or((rest, ""));
            (
                operation.to_owned(),
                format!("{table} using {index}"),
                detail.trim().to_owned(),
            )
        }
        None => (
            operation.to_owned(),
            table.to_owned(),
            rest.trim().to_owned(),
        ),
    }
}

fn entries(tree: &str) -> Vec<(usize, String)> {
    let mut entries: Vec<(usize, String)> = Vec::new();
    for text in tree.lines() {
        let body = text.trim_start_matches(' ');
        match (body.strip_prefix("-> "), entries.last_mut()) {
            (Some(body), _) => {
                entries.push(((text.len() - body.len() - 3) / INDENT, body.to_owned()));
            }
            (None, Some((_, open))) if !body.is_empty() => {
                open.push(' ');
                open.push_str(body);
            }
            _ => {}
        }
    }
    entries
}

pub(crate) fn parse(tree: &str, steps: &mut Vec<Step>) -> Result<(), String> {
    for (depth, text) in entries(tree) {
        let line = line(&text);
        let (operation, target, detail) = split_label(line.label);
        push_measured(
            steps,
            PlanNode {
                depth: u32::try_from(depth).map_err(|_| UNREADABLE)?,
                operation,
                target,
                cost: line.cost,
                rows: line.rows,
                detail,
                timing: None,
            },
            line.raw,
        )?;
    }
    if steps.iter().all(|step| step.raw.is_none()) {
        return Err("MySQL cannot measure this statement.".into());
    }
    Ok(())
}
