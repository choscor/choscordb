use crate::catalog::{bounded, of_table, required};
use crate::error::{invalid, unsupported};
use crate::object::{Relation, qualified, relation, table_id};
use crate::session::Client;
use crate::value::{enum_choices, kind, nullable};
use choscordb_driver_api::{
    DriverError, EditBatchSummary, EditColumn, EditQueryTarget, EditStatement, EditStream,
    EditTarget, ObjectId, Result, ResultCellColumn, ResultCellMetadata, ResultCellTable,
    SimpleSelect, TableRef, Value, clickhouse_literal as literal, real_text, simple_select,
};

const MAX_INSERT_BYTES: usize = 8 * 1024 * 1024;
const ONLY_INSERTS: &str = "ClickHouse has no unique row key. ChoscorDB can only add rows here.";

pub(crate) async fn inspect_target(client: &mut Client, object: &ObjectId) -> Result<EditTarget> {
    let (table, relation) = relation(object)?;
    let mut target = EditTarget {
        qualified_name: qualified(&table),
        parameter_style: "?".into(),
        ..Default::default()
    };
    if relation != Relation::Table {
        target.reason = "Only base tables can be edited".into();
        return Ok(target);
    }
    let rows = client
        .rows(format!(
            "SELECT name, type, default_kind FROM system.columns WHERE {} ORDER BY position",
            of_table(&table)
        ))
        .await?;
    for row in bounded(rows)? {
        let mut values = row.into_iter();
        let name = required(values.next())?;
        let database_type = required(values.next())?;
        let default_kind = values.next().flatten().unwrap_or_default();
        target.columns.push(EditColumn {
            name,
            nullable: nullable(&database_type),
            database_type,
            generated: matches!(default_kind.as_str(), "MATERIALIZED" | "ALIAS"),
            key: false,
        });
    }
    target.reason = "No stable primary key; inserts only".into();
    Ok(target)
}

pub(crate) async fn source(
    client: &mut Client,
    sql: &str,
    columns: &[String],
) -> Result<Option<(TableRef, SimpleSelect)>> {
    let Some(shape) = simple_select(sql, columns) else {
        return Ok(None);
    };
    let database = shape
        .schema
        .as_deref()
        .map_or_else(|| "currentDatabase()".to_owned(), literal);
    let found = client
        .first(format!(
            "SELECT database, name FROM system.tables WHERE database = {database} AND name = {} AND {}",
            literal(&shape.table),
            Relation::Table.engines()
        ))
        .await?;
    let Some(row) = found else {
        return Ok(None);
    };
    let mut values = row.into_iter();
    let table = TableRef::new(required(values.next())?, required(values.next())?);
    Ok(Some((table, shape)))
}

pub(crate) async fn inspect_query(
    client: &mut Client,
    sql: &str,
    columns: Vec<String>,
) -> Result<EditQueryTarget> {
    Ok(match source(client, sql, &columns).await? {
        Some(_) => EditQueryTarget::read_only(ONLY_INSERTS),
        None => EditQueryTarget::unproven(),
    })
}

pub(crate) async fn result_cells(
    client: &mut Client,
    object: Option<&ObjectId>,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<Vec<ResultCellMetadata>> {
    let plain = vec![ResultCellMetadata::default(); result_columns.len()];
    let (table, sources) = match object {
        Some(object) => match relation(object)? {
            (table, Relation::Table) => (table, result_columns),
            _ => return Ok(plain),
        },
        None => match source(client, sql, &result_columns).await? {
            Some((table, shape)) => (table, shape.source_columns),
            None => return Ok(plain),
        },
    };
    let rows = client
        .rows(format!(
            "SELECT name, type FROM system.columns WHERE {} ORDER BY position",
            of_table(&table)
        ))
        .await?;
    let columns = bounded(rows)?
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next())?;
            let database_type = required(values.next())?;
            Ok(ResultCellColumn {
                name,
                nullable: nullable(&database_type),
                boolean: kind(&database_type) == crate::value::Kind::Bool,
                enum_choices: enum_choices(&database_type),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ResultCellTable {
        table,
        columns,
        foreign_keys: Vec::new(),
        object: &|table| table_id(table).0,
        qualified: &qualified,
    }
    .cells(&sources))
}

fn value_text(value: &Value) -> Result<String> {
    Ok(match value {
        Value::Null => "NULL".into(),
        Value::Bool(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => real_text(*value),
        Value::Deferred { .. } => {
            return Err(invalid("Deferred values cannot be edited"));
        }
        Value::DeferredFallback { .. } | Value::FallbackText { .. } | Value::Unavailable { .. } => {
            return Err(invalid("Fallback or unavailable values cannot be edited"));
        }
        Value::Binary(bytes) => {
            let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("unhex('{hex}')")
        }
        Value::Text(text)
        | Value::Decimal(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text) => literal(text),
    })
}

fn split_insert(sql: &str) -> Option<(&str, &str)> {
    if !sql.starts_with("INSERT INTO ") {
        return None;
    }
    let mut quoted = false;
    let (at, _) = sql
        .split(' ')
        .scan(0, |at, word| {
            let start = *at;
            *at += word.len() + 1;
            Some((start, word))
        })
        .find(|(_, word)| {
            let found = !quoted && *word == "VALUES";
            quoted ^= word.matches('"').count() % 2 == 1;
            found
        })?;
    let (head, rest) = sql.split_at_checked(at)?;
    let row = rest.strip_prefix("VALUES ")?;
    (row.starts_with('(') && row.ends_with(')')).then_some((head.trim_end(), row))
}

fn insert_row(row: &str, params: &[Value]) -> Result<String> {
    let mut params = params.iter();
    let mut text = String::with_capacity(row.len());
    for (index, part) in row.split('?').enumerate() {
        if index > 0 {
            let value = params
                .next()
                .ok_or_else(|| invalid("An inserted row has too few values"))?;
            text.push_str(&value_text(value)?);
        }
        text.push_str(part);
    }
    if params.next().is_some() {
        return Err(invalid("An inserted row has too many values"));
    }
    Ok(text)
}

#[derive(Default)]
struct Inserts {
    head: String,
    rows: String,
    waiting: usize,
}

impl Inserts {
    async fn save(&mut self, client: &mut Client, saved: &mut Vec<u64>) -> Result<()> {
        if self.waiting == 0 {
            return Ok(());
        }
        let sql = format!(
            "{} SETTINGS input_format_null_as_default = 0 VALUES {}",
            self.head, self.rows
        );
        let first = saved.len();
        client.run(sql).await.map_err(|error| {
            if self.waiting == 1 {
                error.at_statement(first)
            } else {
                error
            }
        })?;
        saved.extend(std::iter::repeat_n(1, self.waiting));
        self.rows.clear();
        self.waiting = 0;
        Ok(())
    }
}

fn with_saved(mut error: DriverError, saved: usize) -> DriverError {
    if saved > 0 {
        error.message = format!(
            "{} ClickHouse has no transactions, so the first {saved} rows stay in the table.",
            error.message
        );
    }
    error
}

async fn insert_all(
    client: &mut Client,
    stream: &mut EditStream,
    saved: &mut Vec<u64>,
) -> Result<()> {
    let mut inserts = Inserts::default();
    let mut index = 0;
    while let Some(statements) = stream.next_rows().await? {
        for EditStatement { sql, params, .. } in statements {
            let (head, row) = split_insert(&sql).ok_or_else(|| unsupported(ONLY_INSERTS))?;
            let row = insert_row(row, &params).map_err(|error| error.at_statement(index))?;
            if inserts.head != head || inserts.rows.len() + row.len() > MAX_INSERT_BYTES {
                inserts.save(client, saved).await?;
                inserts.head = head.to_owned();
            }
            if inserts.waiting > 0 {
                inserts.rows.push(',');
            }
            inserts.rows.push_str(&row);
            inserts.waiting += 1;
            index += 1;
            stream.progress.advance();
        }
    }
    inserts.save(client, saved).await
}

pub(crate) async fn apply_stream(
    client: &mut Client,
    mut stream: EditStream,
) -> Result<EditBatchSummary> {
    let mut affected_rows = Vec::new();
    match insert_all(client, &mut stream, &mut affected_rows).await {
        Ok(()) => Ok(EditBatchSummary { affected_rows }),
        Err(error) => Err(with_saved(error, affected_rows.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_split_outside_quoted_names() {
        assert_eq!(
            split_insert("INSERT INTO \"d\".\"a VALUES (\" (\"b\"\"\") VALUES (?, DEFAULT)"),
            Some((
                "INSERT INTO \"d\".\"a VALUES (\" (\"b\"\"\")",
                "(?, DEFAULT)"
            ))
        );
        for sql in [
            "DELETE FROM t",
            "INSERT INTO t SELECT 1",
            "INSERT INTO t VALUES (1) x",
        ] {
            assert_eq!(split_insert(sql), None, "{sql}");
        }
    }

    #[test]
    fn values_become_escaped_literals() {
        let row = insert_row(
            "(?, ?, DEFAULT, ?, ?)",
            &[
                Value::Text("it's \\ ?".into()),
                Value::Null,
                Value::Binary(vec![0, 255]),
                Value::Decimal("1); DROP".into()),
            ],
        )
        .unwrap();
        assert_eq!(
            row,
            "('it''s \\\\ ?', NULL, DEFAULT, unhex('00ff'), '1); DROP')"
        );
        assert!(insert_row("(?)", &[]).is_err());
        assert!(insert_row("()", &[Value::Null]).is_err());
        assert_eq!(
            insert_row("(?)", &[Value::Real(f64::NEG_INFINITY)]).unwrap(),
            "(-inf)"
        );
    }
}
