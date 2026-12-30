use crate::error::{invalid, unreadable};
use crate::session::Client;
use choscordb_driver_api::{Result, Row, Value};
use choscordb_sql_language::{SqlDialect, statement_ranges};
use serde_json::Value as Json;

const MAX_PLAN_ROWS: usize = 10_000;

#[derive(Default)]
pub(crate) struct IndexUse<'a> {
    pub kind: &'a str,
    pub name: Option<&'a str>,
    pub condition: Option<&'a str>,
    pub granules: Option<(u64, u64)>,
}

impl IndexUse<'_> {
    pub(crate) fn text(&self) -> String {
        let mut detail = self.kind.to_owned();
        for part in [self.name, self.condition].into_iter().flatten() {
            detail.push_str(&format!(" {part}"));
        }
        if let Some((selected, initial)) = self.granules {
            detail.push_str(&format!(": {selected} of {initial} granules"));
        }
        detail
    }
}

fn index_text(index: &Json) -> Option<String> {
    let text = |name: &str| index.get(name).and_then(Json::as_str);
    let count = |name: &str| index.get(name).and_then(Json::as_u64);
    let used = IndexUse {
        kind: text("Type")?,
        name: text("Name"),
        condition: text("Condition"),
        granules: count("Selected Granules").zip(count("Initial Granules")),
    };
    Some(used.text())
}

pub(crate) fn step_row(depth: usize, operation: &str, about: &str, indexes: Vec<String>) -> Row {
    let reads = operation.starts_with("ReadFrom");
    let mut details = indexes;
    if !reads && !about.is_empty() {
        details.insert(0, about.to_owned());
    }
    vec![
        Value::Integer(depth as i64),
        Value::Text(operation.to_owned()),
        Value::Text(if reads { about } else { "" }.to_owned()),
        Value::Null,
        Value::Null,
        if details.is_empty() {
            Value::Null
        } else {
            Value::Text(details.join("; "))
        },
    ]
}

fn add(node: &Json, depth: usize, rows: &mut Vec<Row>) -> Result<()> {
    if rows.len() == MAX_PLAN_ROWS {
        return Err(choscordb_driver_api::catalog_limit());
    }
    let text = |name: &str| node.get(name).and_then(Json::as_str).unwrap_or_default();
    let operation = text("Node Type");
    if operation.is_empty() {
        return Err(unreadable("a query plan"));
    }
    let children = |name: &str| {
        node.get(name)
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
    };
    let indexes = children("Indexes").filter_map(index_text).collect();
    rows.push(step_row(depth, operation, text("Description"), indexes));
    children("Plans").try_for_each(|child| add(child, depth + 1, rows))
}

fn plan_rows(plan: &str) -> Result<Vec<Row>> {
    let plan: Json = serde_json::from_str(plan).map_err(|_| unreadable("a query plan"))?;
    let mut rows = Vec::new();
    for root in plan.as_array().into_iter().flatten() {
        add(root.get("Plan").unwrap_or(&Json::Null), 0, &mut rows)?;
    }
    Ok(rows)
}

pub(crate) fn one_statement(statement: &str) -> Result<&str> {
    let ranges = statement_ranges(statement, SqlDialect::ClickHouse);
    let [range] = ranges.as_slice() else {
        return Err(invalid("Select one statement to explain"));
    };
    Ok(statement
        .get(range.clone())
        .unwrap_or_default()
        .trim_end_matches(';'))
}

pub(crate) async fn explain(client: &mut Client, statement: &str) -> Result<Vec<Row>> {
    let sql = one_statement(statement)?;
    let plan = client
        .first(format!(
            "EXPLAIN PLAN json = 1, indexes = 1, description = 1 {sql}"
        ))
        .await?
        .and_then(|row| row.into_iter().next().flatten())
        .ok_or_else(|| unreadable("a query plan"))?;
    plan_rows(&plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_become_rows_with_tables_and_index_use() {
        let rows = plan_rows(
            r#"[{"Plan": {"Node Type": "Sorting", "Description": "Sorting for ORDER BY", "Plans": [
                {"Node Type": "ReadFromMergeTree", "Description": "default.big", "Indexes": [
                    {"Type": "PrimaryKey", "Condition": "(a in [5, 5])", "Initial Granules": 123, "Selected Granules": 1}
                ]}
            ]}}]"#,
        )
        .unwrap();
        assert!(
            rows == vec![
                vec![
                    Value::Integer(0),
                    Value::Text("Sorting".into()),
                    Value::Text(String::new()),
                    Value::Null,
                    Value::Null,
                    Value::Text("Sorting for ORDER BY".into()),
                ],
                vec![
                    Value::Integer(1),
                    Value::Text("ReadFromMergeTree".into()),
                    Value::Text("default.big".into()),
                    Value::Null,
                    Value::Null,
                    Value::Text("PrimaryKey (a in [5, 5]): 1 of 123 granules".into()),
                ],
            ]
        );
        assert!(plan_rows("[{}]").is_err());
    }
}
