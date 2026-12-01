use crate::session::{Cancellation, Guard, blocking, settle};
use crate::statement::server_text;
use choscordb_driver_api::{DriverError, ErrorKind, Result, Row, Value};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

static NEXT_PLAN: AtomicU64 = AtomicU64::new(1);

const PLAN_SQL: &str = "SELECT depth, operation, options, object_owner, object_name, TO_CHAR(cost), TO_CHAR(cardinality), access_predicates, filter_predicates FROM plan_table WHERE statement_id = :1 ORDER BY id";

pub(crate) type PlanRow = (
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(crate) fn explained_text(statement: &str) -> Result<&str> {
    let text = server_text(statement).trim();
    if text.is_empty() {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Enter a statement to explain",
        ));
    }
    let first = text
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .next()
        .unwrap_or(text);
    if first.eq_ignore_ascii_case("EXPLAIN") {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "The statement is already an EXPLAIN statement",
        ));
    }
    Ok(text)
}

fn count(text: Option<String>) -> Value {
    match text {
        None => Value::Null,
        Some(text) => match text.parse::<i64>() {
            Ok(number) => Value::Integer(number),
            Err(_) => Value::Decimal(text),
        },
    }
}

fn text_or_null(text: Option<String>) -> Value {
    text.map_or(Value::Null, Value::Text)
}

pub(crate) fn plan_row(row: PlanRow) -> Row {
    let (depth, operation, options, owner, name, cost, cardinality, access, filter) = row;
    let operation = match (operation, options) {
        (Some(operation), Some(options)) => format!("{operation} {options}"),
        (Some(operation), None) => operation,
        (None, Some(options)) => options,
        (None, None) => String::new(),
    };
    let target = match (owner, name) {
        (Some(owner), Some(name)) => format!("{owner}.{name}"),
        (None, Some(name)) => name,
        (_, None) => String::new(),
    };
    let detail: Vec<String> = [access, filter].into_iter().flatten().collect();
    vec![
        depth.map_or(Value::Null, Value::Integer),
        Value::Text(operation),
        Value::Text(target),
        count(cost),
        count(cardinality),
        text_or_null((!detail.is_empty()).then(|| detail.join("; "))),
    ]
}

fn plan(
    conn: &oracle::Connection,
    statement_id: &str,
    text: &str,
) -> (oracle::Result<Vec<PlanRow>>, oracle::Result<()>) {
    let active = match conn.query_row_as::<Option<String>>(
        "SELECT dbms_transaction.local_transaction_id FROM dual",
        &[],
    ) {
        Ok(id) => id.is_some(),
        Err(error) => return (Err(error), Ok(())),
    };
    if active && let Err(error) = conn.execute(&format!("SAVEPOINT {statement_id}"), &[]) {
        return (Err(error), Ok(()));
    }
    let rows = conn
        .execute(
            &format!("EXPLAIN PLAN SET STATEMENT_ID = '{statement_id}' FOR {text}"),
            &[],
        )
        .and_then(|_| {
            conn.query_as::<PlanRow>(PLAN_SQL, &[&statement_id])?
                .collect::<oracle::Result<Vec<_>>>()
        });
    let cleanup = if active {
        conn.execute(&format!("ROLLBACK TO SAVEPOINT {statement_id}"), &[])
            .map(drop)
    } else {
        conn.rollback()
    };
    (rows, cleanup)
}

pub(crate) async fn explain_plan_rows(
    conn: &Arc<oracle::Connection>,
    cancel: &Cancellation,
    statement: &str,
) -> Result<Vec<Row>> {
    let text = explained_text(statement)?.to_owned();
    let statement_id = format!(
        "CHOSCOR_PLAN_{}_{}",
        std::process::id(),
        NEXT_PLAN.fetch_add(1, Ordering::Relaxed)
    );
    let ((rows, cleanup), interrupt) = blocking(
        conn,
        Guard {
            cancel: Some(cancel),
            deadline: None,
        },
        move |conn| plan(conn, &statement_id, &text),
    )
    .await?;
    match (settle((rows, interrupt)), settle((cleanup, interrupt))) {
        (Ok(rows), Ok(())) => Ok(rows.into_iter().map(plan_row).collect()),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(plan), Err(cleanup)) => Err(DriverError {
            message: format!("{} The plan also failed: {}", cleanup.message, plan.message),
            ..cleanup
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_rows_have_the_shared_shape() {
        let row = plan_row((
            Some(1),
            Some("TABLE ACCESS".into()),
            Some("FULL".into()),
            Some("APP".into()),
            Some("ORDERS".into()),
            Some("3".into()),
            Some("82".into()),
            Some("\"O\".\"ID\"=\"L\".\"ORDER_ID\"".into()),
            Some("\"O\".\"ID\">0".into()),
        ));
        assert_eq!(
            row,
            vec![
                Value::Integer(1),
                Value::Text("TABLE ACCESS FULL".into()),
                Value::Text("APP.ORDERS".into()),
                Value::Integer(3),
                Value::Integer(82),
                Value::Text("\"O\".\"ID\"=\"L\".\"ORDER_ID\"; \"O\".\"ID\">0".into()),
            ]
        );
        assert_eq!(
            plan_row((
                Some(0),
                Some("SELECT STATEMENT".into()),
                None,
                None,
                None,
                None,
                None,
                None,
                None
            )),
            vec![
                Value::Integer(0),
                Value::Text("SELECT STATEMENT".into()),
                Value::Text(String::new()),
                Value::Null,
                Value::Null,
                Value::Null,
            ]
        );
        assert_eq!(
            count(Some("100000000000000000000".into())),
            Value::Decimal("100000000000000000000".into())
        );
    }

    #[test]
    fn explain_refuses_empty_and_nested_explain_statements() {
        assert_eq!(
            explained_text("SELECT * FROM dual;\n").unwrap(),
            "SELECT * FROM dual"
        );
        for statement in [
            "",
            "  ;",
            "explain plan for select 1 from dual",
            " EXPLAIN PLAN FOR x",
        ] {
            assert_eq!(
                explained_text(statement).unwrap_err().kind,
                ErrorKind::InvalidInput,
                "{statement:?}"
            );
        }
    }
}
