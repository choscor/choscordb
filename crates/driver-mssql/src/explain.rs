use crate::error::invalid;
use crate::session::{Db, Texts};
use choscordb_driver_api::{Result, Row, Value};
use mssql_tds::connection::tds_client::{ResultSet, StatementResult};
use std::collections::HashMap;

const MAX_PLAN_ROWS: usize = 10_000;
const NEEDED: [&str; 9] = [
    "NodeId",
    "Parent",
    "PhysicalOp",
    "LogicalOp",
    "Argument",
    "EstimateRows",
    "TotalSubtreeCost",
    "StmtText",
    "StmtId",
];

pub(crate) fn number(text: Option<&str>) -> Value {
    match text.map(|text| (text, text.parse::<f64>())) {
        None => Value::Null,
        Some((_, Ok(value))) if value.fract() == 0.0 && value.abs() < 1e15 => {
            Value::Integer(value as i64)
        }
        Some((_, Ok(value))) => Value::Decimal(format!("{value:.4}")),
        Some((text, Err(_))) => Value::Text(text.to_owned()),
    }
}

fn target(argument: &str) -> (String, String) {
    let Some(rest) = argument.strip_prefix("OBJECT:(") else {
        return (String::new(), argument.to_owned());
    };
    let Some(end) = rest.find(')') else {
        return (String::new(), argument.to_owned());
    };
    let name = rest[..end].replace(['[', ']'], "");
    let detail = rest[end + 1..].trim_start_matches(',').trim();
    (name, detail.to_owned())
}

pub(crate) fn plan_rows(columns: &[usize; 9], rows: &[Texts]) -> Result<Vec<Row>> {
    let mut depths = HashMap::<(String, String), i64>::new();
    let mut plan = Vec::with_capacity(rows.len());
    for row in rows {
        let field = |index: usize| row.get(columns[index]).and_then(Option::as_ref);
        let statement = field(8).cloned().unwrap_or_default();
        let node = field(0).cloned().unwrap_or_default();
        let parent = field(1).cloned().unwrap_or_default();
        let depth = depths
            .get(&(statement.clone(), parent))
            .map_or(0, |depth| depth + 1);
        depths.insert((statement, node), depth);
        let (operation, (name, detail)) = match (field(2), field(3)) {
            (Some(physical), logical) => (
                match logical {
                    Some(logical) if logical != physical => format!("{physical} ({logical})"),
                    _ => physical.clone(),
                },
                target(field(4).map_or("", String::as_str)),
            ),
            (None, _) => (
                "Statement".to_owned(),
                (
                    String::new(),
                    field(7).map_or_else(String::new, |text| text.trim().to_owned()),
                ),
            ),
        };
        plan.push(vec![
            Value::Integer(depth),
            Value::Text(operation),
            Value::Text(name),
            number(field(6).map(String::as_str)),
            number(field(5).map(String::as_str)),
            if detail.is_empty() {
                Value::Null
            } else {
                Value::Text(detail)
            },
        ]);
    }
    Ok(plan)
}

async fn showplan(db: &mut Db, statement: &str) -> Result<Vec<Row>> {
    let mut result = db.batch(statement.to_owned()).await?;
    let mut columns = None;
    let mut rows: Vec<Texts> = Vec::new();
    while result != StatementResult::End {
        if result == StatementResult::Rows {
            let names = db.client.get_metadata();
            let mut found = [0; 9];
            for (slot, needed) in found.iter_mut().zip(NEEDED) {
                *slot = names
                    .iter()
                    .position(|column| column.column_name == needed)
                    .ok_or_else(|| {
                        invalid("SQL Server did not return a plan for this statement")
                    })?;
            }
            columns = Some(found);
            while let Some(row) = db.next_row().await? {
                if rows.len() == MAX_PLAN_ROWS {
                    return Err(choscordb_driver_api::catalog_limit());
                }
                rows.push(row.into_iter().map(crate::value::text).collect());
            }
        }
        result = db.advance().await?;
    }
    match columns {
        Some(columns) => plan_rows(&columns, &rows),
        None => Err(invalid("SQL Server has no plan for this statement")),
    }
}

pub(crate) fn one_batch(statement: &str) -> Result<&str> {
    let batches = choscordb_sql_language::tsql_batches(statement).map_err(|e| invalid(&e))?;
    let [batch] = batches.as_slice() else {
        return Err(invalid("Explain one batch at a time"));
    };
    Ok(&statement[batch.range.clone()])
}

pub(crate) async fn restore(db: &mut Db, setting: &str) -> Result<()> {
    if db.client.command_is_busy() {
        db.client
            .close_query()
            .await
            .map_err(crate::error::from_tds)?;
    }
    db.rearm();
    db.run(setting).await
}

pub(crate) async fn explain(db: &mut Db, statement: &str) -> Result<Vec<Row>> {
    let statement = one_batch(statement)?;
    db.run("SET SHOWPLAN_ALL ON").await?;
    let plan = showplan(db, statement).await;
    restore(db, "SET SHOWPLAN_ALL OFF").await?;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_rows_have_the_shared_shape() {
        let columns = [0, 1, 2, 3, 4, 5, 6, 7, 8];
        let row = |values: [&str; 9]| -> Texts {
            values
                .iter()
                .map(|value| (!value.is_empty()).then(|| (*value).to_owned()))
                .collect()
        };
        let plan = plan_rows(
            &columns,
            &[
                row([
                    "1",
                    "0",
                    "",
                    "",
                    "",
                    "2",
                    "0.0065704",
                    "SELECT * FROM t",
                    "1",
                ]),
                row([
                    "3",
                    "1",
                    "Nested Loops",
                    "Inner Join",
                    "OUTER REFERENCES:([a])",
                    "2.5",
                    "0.0065",
                    "x",
                    "1",
                ]),
                row([
                    "4",
                    "3",
                    "Clustered Index Seek",
                    "Clustered Index Seek",
                    "OBJECT:([db].[dbo].[t].[pk]), SEEK:([id]=(1)) ORDERED FORWARD",
                    "1",
                    "0.0032",
                    "x",
                    "1",
                ]),
            ],
        )
        .unwrap();
        assert_eq!(
            plan[0],
            vec![
                Value::Integer(0),
                Value::Text("Statement".into()),
                Value::Text(String::new()),
                Value::Decimal("0.0066".into()),
                Value::Integer(2),
                Value::Text("SELECT * FROM t".into()),
            ]
        );
        assert_eq!(plan[1][0], Value::Integer(1));
        assert_eq!(plan[1][1], Value::Text("Nested Loops (Inner Join)".into()));
        assert_eq!(plan[2][0], Value::Integer(2));
        assert_eq!(plan[2][2], Value::Text("db.dbo.t.pk".into()));
        assert_eq!(
            plan[2][5],
            Value::Text("SEEK:([id]=(1)) ORDERED FORWARD".into())
        );
    }
}
