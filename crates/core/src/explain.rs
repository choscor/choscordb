use crate::plan_timing::{StepTiming, finish};
use choscordb_driver_api::{
    GridEditDriver, MeasuredPlan, MeasuredPlanFormat, MeasuredSteps, NosqlEngine, Row,
    StepMeasurement, Value,
};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;

pub const MAX_PLAN_NODES: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanNode {
    pub depth: u32,
    pub operation: String,
    pub target: String,
    pub cost: String,
    pub rows: String,
    pub detail: String,
    pub timing: Option<StepTiming>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Step {
    pub node: PlanNode,
    pub raw: Option<StepMeasurement>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanReport {
    pub nodes: Vec<PlanNode>,
    pub summary: String,
}

pub(crate) const UNREADABLE: &str = "The database returned a plan that ChoscorDB cannot read.";
pub const PLAN_UNSUPPORTED: &str = "This database driver cannot show query plans.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplainRequest {
    Query(String),
    DriverPlan(String),
    Measure(MeasuredPlan),
}

impl ExplainRequest {
    pub fn sql(&self) -> &str {
        match self {
            Self::Query(sql) | Self::DriverPlan(sql) | Self::Measure(MeasuredPlan { sql, .. }) => {
                sql
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanSource {
    Sql(GridEditDriver),
    Nosql(NosqlEngine),
}

impl PlanSource {
    pub fn from_id(driver: &str) -> Option<Self> {
        let sql = GridEditDriver::from_id(driver).map(Self::Sql);
        sql.or_else(|| NosqlEngine::from_id(driver).map(Self::Nosql))
    }
}

impl From<GridEditDriver> for PlanSource {
    fn from(driver: GridEditDriver) -> Self {
        Self::Sql(driver)
    }
}

pub fn planned_statement(source: PlanSource, statement: &str) -> Result<&str, String> {
    let statement = statement.trim();
    let statement = match statement.strip_suffix('/') {
        Some(rest) if source == PlanSource::Sql(GridEditDriver::Oracle) => rest,
        _ => statement,
    };
    let statement = statement.trim().trim_end_matches(';').trim();
    if statement.is_empty() {
        return Err("Place the cursor in a statement to explain.".into());
    }
    if statement
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("explain"))
    {
        return Err("The statement is already an EXPLAIN statement.".into());
    }
    Ok(statement)
}

pub fn explain_sql(
    source: impl Into<PlanSource>,
    statement: &str,
) -> Result<ExplainRequest, String> {
    let source = source.into();
    let statement = planned_statement(source, statement)?;
    let PlanSource::Sql(driver) = source else {
        return Ok(ExplainRequest::DriverPlan(statement.to_owned()));
    };
    let prefix = match driver {
        GridEditDriver::Postgres | GridEditDriver::Duckdb => "EXPLAIN (FORMAT JSON)",
        GridEditDriver::Mysql => "EXPLAIN FORMAT=JSON",
        GridEditDriver::Sqlite => "EXPLAIN QUERY PLAN",
        GridEditDriver::Oracle | GridEditDriver::SqlServer | GridEditDriver::ClickHouse => {
            return Ok(ExplainRequest::DriverPlan(statement.to_owned()));
        }
    };
    Ok(ExplainRequest::Query(format!("{prefix} {statement}")))
}

pub fn parse_explain(source: impl Into<PlanSource>, rows: &[Row]) -> Result<PlanReport, String> {
    let mut nodes = Vec::new();
    match source.into() {
        PlanSource::Sql(driver) => sql_plan(driver, rows, &mut nodes)?,
        PlanSource::Nosql(_) => driver_plan(rows, &mut nodes)?,
    }
    if nodes.is_empty() {
        return Err(UNREADABLE.into());
    }
    Ok(PlanReport {
        summary: format!("{} The statement did not run.", step_count(nodes.len())),
        nodes: nodes.into_iter().map(|step| step.node).collect(),
    })
}

fn sql_plan(driver: GridEditDriver, rows: &[Row], nodes: &mut Vec<Step>) -> Result<(), String> {
    match driver {
        GridEditDriver::Sqlite => sqlite_plan(rows, nodes)?,
        GridEditDriver::Postgres => {
            let plans = json_cell(rows, 0)?;
            for plan in plans.as_array().ok_or(UNREADABLE)? {
                let root = plan
                    .get("Plan")
                    .and_then(Json::as_object)
                    .ok_or(UNREADABLE)?;
                postgres_node(root, 0, 1.0, nodes)?;
            }
        }
        GridEditDriver::Mysql => {
            let plan = json_cell(rows, 0)?;
            for (key, value) in plan.as_object().ok_or(UNREADABLE)? {
                mysql_node(key, value, 0, nodes)?;
            }
        }
        GridEditDriver::Duckdb => {
            let plans = json_cell(rows, 1)?;
            for root in plans.as_array().ok_or(UNREADABLE)? {
                duckdb_node(root, 0, nodes)?;
            }
        }
        GridEditDriver::Oracle | GridEditDriver::SqlServer | GridEditDriver::ClickHouse => {
            driver_plan(rows, nodes)?
        }
    }
    Ok(())
}

pub fn parse_measured(format: MeasuredPlanFormat, rows: &[Row]) -> Result<PlanReport, String> {
    let mut steps = Vec::new();
    let total = match format {
        MeasuredPlanFormat::DriverSteps => return Err(UNREADABLE.into()),
        MeasuredPlanFormat::PostgresJson => {
            let plans = json_cell(rows, 0)?;
            let plan = plans.get(0).ok_or(UNREADABLE)?;
            let root = plan
                .get("Plan")
                .and_then(Json::as_object)
                .ok_or(UNREADABLE)?;
            postgres_node(root, 0, 1.0, &mut steps)?;
            plan.get("Execution Time").and_then(Json::as_f64)
        }
        MeasuredPlanFormat::MysqlTree => {
            let tree = rows
                .first()
                .and_then(|row| row.first())
                .and_then(text)
                .ok_or(UNREADABLE)?;
            crate::mysql_tree::parse(tree, &mut steps)?;
            None
        }
        MeasuredPlanFormat::MariadbJson => {
            let plan = json_cell(rows, 0)?;
            for (key, value) in plan.as_object().ok_or(UNREADABLE)? {
                if key != "query_optimization" {
                    mysql_node(key, value, 0, &mut steps)?;
                }
            }
            None
        }
        MeasuredPlanFormat::DuckdbJson => {
            let plan = json_cell(rows, 1)?;
            for root in children(&plan, "operator") {
                duckdb_measured(root, &mut steps)?;
            }
            plan.pointer("/query/total_time")
                .and_then(Json::as_f64)
                .map(|seconds| seconds * 1000.0)
        }
    };
    if steps.is_empty() {
        return Err(UNREADABLE.into());
    }
    let mut report = finish(steps, total);
    if format == MeasuredPlanFormat::DuckdbJson {
        report
            .summary
            .push_str(" Step times add the work of all threads.");
    }
    Ok(report)
}

pub(crate) fn step_count(steps: usize) -> String {
    match steps {
        1 => "1 step.".to_owned(),
        steps => format!("{steps} steps."),
    }
}

pub(crate) fn push(steps: &mut Vec<Step>, node: PlanNode) -> Result<(), String> {
    push_measured(steps, node, None)
}

pub(crate) fn push_measured(
    steps: &mut Vec<Step>,
    node: PlanNode,
    raw: Option<StepMeasurement>,
) -> Result<(), String> {
    if steps.len() >= MAX_PLAN_NODES {
        return Err(format!("The plan has more than {MAX_PLAN_NODES} steps."));
    }
    steps.push(Step { node, raw });
    Ok(())
}

fn children<'a>(plan: &'a Json, key: &str) -> impl Iterator<Item = &'a Json> {
    plan.get(key).and_then(Json::as_array).into_iter().flatten()
}

fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Text(text) | Value::Json(text) => Some(text),
        _ => None,
    }
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Integer(value) => Some(*value),
        _ => text(value).and_then(|text| text.parse().ok()),
    }
}

fn json_cell(rows: &[Row], column: usize) -> Result<Json, String> {
    let text = rows
        .first()
        .and_then(|row| row.get(column))
        .and_then(text)
        .ok_or(UNREADABLE)?;
    serde_json::from_str(text).map_err(|_| UNREADABLE.into())
}

fn sqlite_plan(rows: &[Row], nodes: &mut Vec<Step>) -> Result<(), String> {
    let mut depths: HashMap<i64, u32> = HashMap::new();
    for row in rows {
        let [id, parent, _, detail] = row.as_slice() else {
            return Err(UNREADABLE.into());
        };
        let (Some(id), Some(parent), Some(detail)) = (integer(id), integer(parent), text(detail))
        else {
            return Err(UNREADABLE.into());
        };
        let depth = depths.get(&parent).map_or(0, |depth| depth + 1);
        depths.insert(id, depth);
        push(
            nodes,
            PlanNode {
                depth,
                operation: detail.to_owned(),
                ..PlanNode::default()
            },
        )?;
    }
    Ok(())
}

fn plan_number(value: &Value) -> Result<String, String> {
    match value {
        Value::Integer(count) => Ok(count.to_string()),
        Value::Decimal(count) => Ok(count.clone()),
        Value::Null => Ok(String::new()),
        _ => Err(UNREADABLE.into()),
    }
}

fn driver_node(row: &Row) -> Result<PlanNode, String> {
    let [
        Value::Integer(depth),
        Value::Text(operation),
        Value::Text(target),
        cost,
        estimate,
        detail,
    ] = row.as_slice()
    else {
        return Err(UNREADABLE.into());
    };
    let detail = match detail {
        Value::Text(detail) => detail.split_whitespace().collect::<Vec<_>>().join(" "),
        Value::Null => String::new(),
        _ => return Err(UNREADABLE.into()),
    };
    Ok(PlanNode {
        depth: u32::try_from(*depth).map_err(|_| UNREADABLE)?,
        operation: operation.clone(),
        target: target.clone(),
        cost: plan_number(cost)?,
        rows: plan_number(estimate)?,
        detail,
        timing: None,
    })
}

fn driver_plan(rows: &[Row], nodes: &mut Vec<Step>) -> Result<(), String> {
    rows.iter()
        .try_for_each(|row| push(nodes, driver_node(row)?))
}

pub(crate) fn measured_steps(plan: MeasuredSteps) -> Result<PlanReport, String> {
    let mut steps = Vec::new();
    for step in plan.steps {
        push_measured(&mut steps, driver_node(&step.plan)?, step.measurement)?;
    }
    if steps.is_empty() {
        return Err(UNREADABLE.into());
    }
    let mut report = finish(steps, plan.total_ms);
    if !plan.note.is_empty() {
        report.summary.push(' ');
        report.summary.push_str(plan.note);
    }
    Ok(report)
}

fn scalar(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Number(number)) => number.to_string(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| scalar(Some(item)))
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn target(table: String, index: String) -> String {
    match (table.is_empty(), index.is_empty()) {
        (_, true) => table,
        (true, false) => index,
        (false, false) => format!("{table} using {index}"),
    }
}

const POSTGRES_DETAILS: [&str; 7] = [
    "Join Type",
    "Filter",
    "Index Cond",
    "Hash Cond",
    "Merge Cond",
    "Sort Key",
    "Group Key",
];

fn postgres_timing(plan: &Map<String, Json>, processes: f64) -> Option<StepMeasurement> {
    let number = |key: &str| plan.get(key).and_then(Json::as_f64);
    let name = |key: &str| plan.get(key).and_then(Json::as_str);
    let loops = number("Actual Loops")?;
    Some(StepMeasurement {
        with_children_ms: number("Actual Total Time").map(|time| time * loops / processes),
        rows: number("Actual Rows").map(|rows| rows * loops),
        loops,
        defines: name("Subplan Name")
            .and_then(|name| name.strip_prefix("CTE "))
            .map(str::to_owned),
        reads: name("CTE Name").map(str::to_owned),
        ..StepMeasurement::default()
    })
}

fn postgres_node(
    plan: &Map<String, Json>,
    depth: u32,
    processes: f64,
    nodes: &mut Vec<Step>,
) -> Result<(), String> {
    let number = |key: &str| plan.get(key).and_then(Json::as_f64);
    let cost = match (number("Startup Cost"), number("Total Cost")) {
        (Some(startup), Some(total)) => format!("{startup:.2}..{total:.2}"),
        _ => String::new(),
    };
    let detail = POSTGRES_DETAILS
        .iter()
        .filter_map(|key| {
            let value = scalar(plan.get(*key));
            (!value.is_empty()).then(|| format!("{key}: {value}"))
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let raw = postgres_timing(plan, processes);
    let loops = raw.as_ref().map(|raw| raw.loops);
    push_measured(
        nodes,
        PlanNode {
            depth,
            operation: scalar(plan.get("Node Type")),
            target: target(
                scalar(plan.get("Relation Name").or_else(|| plan.get("CTE Name"))),
                scalar(plan.get("Index Name")),
            ),
            cost,
            rows: scalar(plan.get("Plan Rows")),
            detail,
            timing: None,
        },
        raw,
    )?;
    let gathers = scalar(plan.get("Node Type")).starts_with("Gather");
    for child in plan
        .get("Plans")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let child = child.as_object().ok_or(UNREADABLE)?;
        let runs = child.get("Actual Loops").and_then(Json::as_f64);
        let processes = match (gathers, runs, loops) {
            (true, Some(runs), Some(loops)) if loops > 0.0 => processes * (runs / loops).max(1.0),
            _ => processes,
        };
        postgres_node(child, depth + 1, processes, nodes)?;
    }
    Ok(())
}

fn duckdb_measured(plan: &Json, steps: &mut Vec<Step>) -> Result<(), String> {
    let name = plan.get("name").and_then(Json::as_str).unwrap_or_default();
    if !matches!(name, "RESULT_COLLECTOR" | "EXPLAIN_ANALYZE") {
        return duckdb_node(plan, 0, steps);
    }
    children(plan, "children").try_for_each(|child| duckdb_measured(child, steps))
}

fn duckdb_timing(plan: &Map<String, Json>) -> Option<StepMeasurement> {
    let seconds = plan.get("timing").and_then(Json::as_f64)?;
    Some(StepMeasurement {
        own_ms: Some(seconds * 1000.0),
        rows: plan.get("intermediate_rows").and_then(Json::as_f64),
        loops: 1.0,
        ..StepMeasurement::default()
    })
}

fn duckdb_node(plan: &Json, depth: u32, nodes: &mut Vec<Step>) -> Result<(), String> {
    let plan = plan.as_object().ok_or(UNREADABLE)?;
    let operation = plan
        .get("name")
        .and_then(Json::as_str)
        .ok_or(UNREADABLE)?
        .trim();
    let mut target = String::new();
    let mut rows = String::new();
    let mut detail = Vec::new();
    for (key, value) in plan
        .get("extra_info")
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
    {
        let value = match value {
            Json::Array(values) => values
                .iter()
                .map(|value| scalar(Some(value)))
                .collect::<Vec<_>>()
                .join(", "),
            value => scalar(Some(value)),
        };
        match key.as_str() {
            "Table" => target = value,
            "Estimated Cardinality" => rows = value,
            _ => detail.push(format!("{key}: {value}")),
        }
    }
    push_measured(
        nodes,
        PlanNode {
            depth,
            operation: operation.into(),
            target,
            cost: String::new(),
            rows,
            detail: detail.join("; "),
            timing: None,
        },
        duckdb_timing(plan),
    )?;
    for child in plan
        .get("children")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        duckdb_node(child, depth + 1, nodes)?;
    }
    Ok(())
}

fn mariadb_timing(key: &str, fields: &Map<String, Json>) -> Option<StepMeasurement> {
    let number = |name: &str| fields.get(name).and_then(Json::as_f64);
    let loops = number("r_loops")?;
    let total = number("r_total_time_ms");
    let parts: Vec<f64> = fields
        .iter()
        .filter(|(name, _)| name.starts_with("r_") && name.ends_with("_time_ms"))
        .filter(|(name, _)| *name != "r_total_time_ms")
        .filter_map(|(_, value)| value.as_f64())
        .collect();
    let block = key == "query_block";
    let own = if parts.is_empty() {
        total
    } else {
        Some(parts.iter().sum())
    };
    Some(StepMeasurement {
        own_ms: own.filter(|_| !block),
        with_children_ms: total.filter(|_| block),
        rows: number("r_rows")
            .map(|rows| rows * loops)
            .or_else(|| number("r_output_rows")),
        loops,
        ..StepMeasurement::default()
    })
}

fn mysql_node(key: &str, value: &Json, depth: u32, nodes: &mut Vec<Step>) -> Result<(), String> {
    match value {
        Json::Object(fields) => {
            let mut operation = key.replace('_', " ");
            if let Some(access) = fields.get("access_type").and_then(Json::as_str) {
                operation = format!("{operation} ({access})");
            }
            let costs = fields.get("cost_info");
            let cost = ["query_cost", "prefix_cost"]
                .iter()
                .map(|name| scalar(costs.and_then(|costs| costs.get(*name))))
                .find(|cost| !cost.is_empty())
                .unwrap_or_else(|| scalar(fields.get("cost")));
            let rows = ["rows_examined_per_scan", "rows"]
                .iter()
                .map(|name| scalar(fields.get(*name)))
                .find(|rows| !rows.is_empty())
                .unwrap_or_default();
            let condition = scalar(fields.get("attached_condition"));
            push_measured(
                nodes,
                PlanNode {
                    depth,
                    operation,
                    target: target(scalar(fields.get("table_name")), scalar(fields.get("key"))),
                    cost,
                    rows,
                    detail: if condition.is_empty() {
                        condition
                    } else {
                        format!("Condition: {condition}")
                    },
                    timing: None,
                },
                mariadb_timing(key, fields),
            )?;
            for (child, value) in fields {
                if !matches!(child.as_str(), "cost_info" | "r_engine_stats") {
                    mysql_children(child, value, depth + 1, nodes)?;
                }
            }
        }
        Json::Array(_) => mysql_children(key, value, depth, nodes)?,
        _ => {}
    }
    Ok(())
}

fn mysql_children(
    key: &str,
    value: &Json,
    depth: u32,
    nodes: &mut Vec<Step>,
) -> Result<(), String> {
    match value {
        Json::Object(_) => mysql_node(key, value, depth, nodes),
        Json::Array(items) if items.iter().any(Json::is_object) => {
            push(
                nodes,
                PlanNode {
                    depth,
                    operation: key.replace('_', " "),
                    ..PlanNode::default()
                },
            )?;
            for item in items {
                match item.as_object() {
                    Some(wrapper) if wrapper.len() == 1 => {
                        for (inner, value) in wrapper {
                            mysql_node(inner, value, depth + 1, nodes)?;
                        }
                    }
                    Some(_) => mysql_node(key, item, depth + 1, nodes)?,
                    None => {}
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
