use crate::error::{invalid, unreadable};
use crate::explain::{number, one_batch, restore};
use crate::session::Db;
use choscordb_driver_api::{MeasuredStep, MeasuredSteps, Result, StepMeasurement, Value};
use mssql_tds::connection::tds_client::{ResultSet, StatementResult};
use roxmltree::{Document, Node};

const PLAN_COLUMN: &str = "Microsoft SQL Server 2005 XML Showplan";
const PRECISION: &str = "SQL Server measures in whole milliseconds.";

fn operator(node: &Node) -> bool {
    node.tag_name().name() == "RelOp"
}

fn own<'a, 'i>(step: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    let mut found = Vec::new();
    let mut open: Vec<_> = step.children().collect();
    while let Some(node) = open.pop() {
        if !operator(&node) {
            found.push(node);
            open.extend(node.children());
        }
    }
    found.reverse();
    found
}

fn named<'a, 'i>(nodes: &[Node<'a, 'i>], name: &str) -> Vec<Node<'a, 'i>> {
    nodes
        .iter()
        .filter(|node| node.tag_name().name() == name)
        .copied()
        .collect()
}

fn target(nodes: &[Node]) -> String {
    let objects = named(nodes, "Object");
    let Some(object) = objects.first() else {
        return String::new();
    };
    ["Database", "Schema", "Table", "Index"]
        .iter()
        .filter_map(|part| object.attribute(*part))
        .map(|part| part.replace(['[', ']'], ""))
        .collect::<Vec<_>>()
        .join(".")
}

fn detail(nodes: &[Node]) -> Value {
    let conditions: Vec<_> = named(nodes, "Predicate")
        .iter()
        .filter_map(|predicate| {
            predicate
                .children()
                .find_map(|node| node.attribute("ScalarString"))
        })
        .collect();
    if conditions.is_empty() {
        Value::Null
    } else {
        Value::Text(conditions.join("; "))
    }
}

fn measurement(nodes: &[Node]) -> Option<StepMeasurement> {
    let threads = named(nodes, "RunTimeCountersPerThread");
    let read = |thread: &Node, name: &str| thread.attribute(name)?.parse::<f64>().ok();
    let sum = |name: &str| threads.iter().filter_map(|thread| read(thread, name)).sum();
    let executions: f64 = sum("ActualExecutions");
    let working = threads
        .iter()
        .filter(|thread| read(thread, "ActualExecutions").is_some_and(|count| count > 0.0))
        .count();
    let elapsed = threads
        .iter()
        .filter_map(|thread| read(thread, "ActualElapsedms"))
        .reduce(f64::max);
    let batch = threads
        .iter()
        .any(|thread| thread.attribute("ActualExecutionMode") == Some("Batch"));
    (!threads.is_empty()).then(|| StepMeasurement {
        own_ms: elapsed.filter(|_| batch),
        with_children_ms: elapsed.filter(|_| !batch),
        rows: Some(sum("ActualRows")),
        loops: if working > 1 && executions == working as f64 {
            1.0
        } else {
            executions
        },
        ..StepMeasurement::default()
    })
}

fn step(node: Node) -> MeasuredStep {
    let nodes = own(node);
    let depth = node.ancestors().skip(1).filter(operator).count();
    let physical = node.attribute("PhysicalOp").unwrap_or_default();
    let operation = match node.attribute("LogicalOp") {
        Some(logical) if logical != physical => format!("{physical} ({logical})"),
        _ => physical.to_owned(),
    };
    MeasuredStep {
        plan: vec![
            Value::Integer(depth as i64),
            Value::Text(operation),
            Value::Text(target(&nodes)),
            number(node.attribute("EstimatedTotalSubtreeCost")),
            number(node.attribute("EstimateRows")),
            detail(&nodes),
        ],
        measurement: measurement(&nodes),
    }
}

fn read_plan(xml: &str, plan: &mut MeasuredSteps) -> Result<()> {
    let document = Document::parse(xml).map_err(|_| unreadable("a query plan"))?;
    plan.steps
        .extend(document.descendants().filter(operator).map(step));
    let elapsed = document
        .descendants()
        .filter(|node| node.tag_name().name() == "QueryTimeStats")
        .filter_map(|node| node.attribute("ElapsedTime")?.parse::<f64>().ok())
        .reduce(|total, time| total + time);
    if let Some(elapsed) = elapsed {
        *plan.total_ms.get_or_insert_default() += elapsed;
    }
    Ok(())
}

async fn run(db: &mut Db, statement: &str) -> Result<MeasuredSteps> {
    let mut result = db.batch(statement.to_owned()).await?;
    let mut plan = MeasuredSteps {
        note: PRECISION,
        ..MeasuredSteps::default()
    };
    while result != StatementResult::End {
        if result == StatementResult::Rows {
            let is_plan = matches!(
                db.client.get_metadata().as_slice(),
                [column] if column.column_name == PLAN_COLUMN
            );
            while let Some(row) = db.next_row().await? {
                if is_plan && let Some(xml) = row.into_iter().next().and_then(crate::value::text) {
                    read_plan(&xml, &mut plan)?;
                }
            }
        }
        result = db.advance().await?;
    }
    if plan.steps.is_empty() {
        return Err(invalid("SQL Server has no plan for this statement"));
    }
    Ok(plan)
}

pub(crate) async fn measure(db: &mut Db, statement: &str) -> Result<MeasuredSteps> {
    let statement = one_batch(statement)?;
    db.run("SET STATISTICS XML ON").await?;
    let plan = run(db, statement).await;
    restore(db, "SET STATISTICS XML OFF").await?;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = r#"<ShowPlanXML xmlns="http://schemas.microsoft.com/sqlserver/2004/07/showplan"><QueryPlan>
      <QueryTimeStats ElapsedTime="21" CpuTime="40"/>
      <RelOp NodeId="0" PhysicalOp="Compute Scalar" LogicalOp="Compute Scalar" EstimateRows="4" EstimatedTotalSubtreeCost="1.5">
        <RelOp NodeId="1" PhysicalOp="Nested Loops" LogicalOp="Inner Join" EstimateRows="4" EstimatedTotalSubtreeCost="1.5">
          <RunTimeInformation><RunTimeCountersPerThread Thread="0" ActualRows="5" ActualElapsedms="20" ActualExecutions="1" ActualExecutionMode="Row"/></RunTimeInformation>
          <RelOp NodeId="2" PhysicalOp="Table Scan" LogicalOp="Table Scan" EstimateRows="90" EstimatedTotalSubtreeCost="1">
            <RunTimeInformation>
              <RunTimeCountersPerThread Thread="0" ActualRows="0" ActualElapsedms="0" ActualExecutions="0" ActualExecutionMode="Batch"/>
              <RunTimeCountersPerThread Thread="1" ActualRows="40" ActualElapsedms="9" ActualExecutions="1" ActualExecutionMode="Batch"/>
              <RunTimeCountersPerThread Thread="2" ActualRows="60" ActualElapsedms="12" ActualExecutions="1" ActualExecutionMode="Batch"/>
            </RunTimeInformation>
            <TableScan><Object Database="[shop]" Schema="[dbo]" Table="[orders]"/>
              <Predicate><ScalarOperator ScalarString="[total]&gt;(10)"/></Predicate></TableScan>
          </RelOp>
          <RelOp NodeId="3" PhysicalOp="Index Seek" LogicalOp="Index Seek" EstimateRows="1" EstimatedTotalSubtreeCost="0.1">
            <RunTimeInformation><RunTimeCountersPerThread Thread="0" ActualRows="100" ActualElapsedms="3" ActualExecutions="100" ActualExecutionMode="Row"/></RunTimeInformation>
          </RelOp>
        </RelOp>
      </RelOp></QueryPlan></ShowPlanXML>"#;

    #[test]
    fn counters_become_one_measurement_for_each_operator() {
        let mut plan = MeasuredSteps::default();
        read_plan(PLAN, &mut plan).unwrap();
        assert_eq!(plan.total_ms, Some(21.0));
        let [scalar, join, scan, seek] = plan.steps.as_slice() else {
            panic!("{plan:?}")
        };
        assert_eq!(scalar.measurement, None);
        assert_eq!(
            join.measurement,
            Some(StepMeasurement {
                with_children_ms: Some(20.0),
                rows: Some(5.0),
                loops: 1.0,
                ..StepMeasurement::default()
            })
        );
        assert_eq!(
            join.plan[1],
            Value::Text("Nested Loops (Inner Join)".into())
        );
        assert_eq!(
            scan.measurement,
            Some(StepMeasurement {
                own_ms: Some(12.0),
                rows: Some(100.0),
                loops: 1.0,
                ..StepMeasurement::default()
            })
        );
        assert_eq!(
            scan.plan,
            vec![
                Value::Integer(2),
                Value::Text("Table Scan".into()),
                Value::Text("shop.dbo.orders".into()),
                Value::Integer(1),
                Value::Integer(90),
                Value::Text("[total]>(10)".into()),
            ]
        );
        assert_eq!(seek.measurement.as_ref().unwrap().loops, 100.0);
    }

    #[test]
    fn a_plan_that_is_not_xml_is_a_typed_failure() {
        assert!(read_plan("<ShowPlanXML", &mut MeasuredSteps::default()).is_err());
    }
}
