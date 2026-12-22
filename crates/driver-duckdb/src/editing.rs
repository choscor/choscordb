use crate::catalog::{HERE, bounded, required, yes};
use crate::error::{from_engine, invalid};
use crate::ffi::Parameter;
use crate::graph::{edges_sql, pair};
use crate::object::{DuckDbObject, Entity, qualified, relation, table_id};
use crate::session::{Db, single};
use choscordb_driver_api::{
    DriverError, EDITS_NEED_NO_TRANSACTION, EditBatchSummary, EditColumn, EditQueryTarget,
    EditStatement, EditStream, EditTarget, ErrorKind, ObjectId, Result, ResultCellColumn,
    ResultCellForeignKey, ResultCellMetadata, ResultCellTable, SimpleSelect, TableRef, Value,
    real_text, simple_select,
};

const EDIT_STATEMENTS: [u32; 4] = [2, 3, 5, 30];

pub(crate) fn inspect_target(db: &Db, object: &ObjectId) -> Result<EditTarget> {
    let table = relation(object)?;
    let mut target = EditTarget {
        qualified_name: qualified(&table),
        parameter_style: "$".into(),
        ..Default::default()
    };
    if !matches!(
        DuckDbObject::parse(object)?,
        DuckDbObject::Entity(Entity::Table, _)
    ) {
        target.reason = "Only base tables can be edited".into();
        return Ok(target);
    }
    let of_table = format!("{HERE} AND schema_name = $1 AND table_name = $2");
    let rows = db.rows(
        &format!(
            "SELECT column_name, data_type, is_nullable, is_generated, coalesce(list_contains((SELECT first(constraint_column_names) FROM duckdb_constraints() WHERE {of_table} AND constraint_type = 'PRIMARY KEY'), column_name), false) FROM duckdb_columns() WHERE {of_table} ORDER BY column_index"
        ),
        &[&table.schema, &table.name],
    )?;
    for row in bounded(rows)? {
        let mut values = row.into_iter();
        let name = required(values.next())?;
        let database_type = required(values.next())?;
        let nullable = yes(values.next());
        let generated = yes(values.next());
        let key = yes(values.next());
        if key {
            target.key_columns.push(name.clone());
        }
        target.columns.push(EditColumn {
            name,
            database_type,
            nullable,
            generated,
            key,
        });
    }
    if target.key_columns.is_empty() {
        target.reason = "No stable primary key; inserts only".into();
    }
    Ok(target)
}

fn source(db: &Db, sql: &str, columns: &[String]) -> Result<Option<(TableRef, SimpleSelect)>> {
    let Some(shape) = simple_select(sql, columns) else {
        return Ok(None);
    };
    let (filter, schema) = match &shape.schema {
        Some(schema) => ("lower(schema_name) = lower($2)", schema.as_str()),
        None => ("schema_name = current_schema() AND $2 = ''", ""),
    };
    let rows = db.rows(
        &format!(
            "SELECT schema_name, table_name FROM duckdb_tables() WHERE {HERE} AND lower(table_name) = lower($1) AND {filter}"
        ),
        &[&shape.table, schema],
    )?;
    let [row] = rows.as_slice() else {
        return Ok(None);
    };
    let mut values = row.iter().cloned();
    let table = TableRef::new(required(values.next())?, required(values.next())?);
    Ok(Some((table, shape)))
}

fn exact_names<'a>(
    sources: Vec<String>,
    known: impl Iterator<Item = &'a String> + Clone,
) -> Vec<String> {
    sources
        .into_iter()
        .map(|source| {
            known
                .clone()
                .find(|name| name.to_lowercase() == source.to_lowercase())
                .cloned()
                .unwrap_or(source)
        })
        .collect()
}

pub(crate) fn inspect_query(db: &Db, sql: &str, columns: &[String]) -> Result<EditQueryTarget> {
    let Some((table, shape)) = source(db, sql, columns)? else {
        return Ok(EditQueryTarget::unproven());
    };
    let target = inspect_target(db, &table_id(&table))?;
    let sources = exact_names(
        shape.source_columns,
        target.columns.iter().map(|column| &column.name),
    );
    Ok(EditQueryTarget::resolve(target, sources, columns.len()))
}

fn enum_choices(db: &Db, database_type: &str) -> Result<Vec<String>> {
    if !database_type.starts_with("ENUM(") {
        return Ok(Vec::new());
    }
    db.rows(
        &format!("SELECT unnest(enum_range(NULL::{database_type}))::VARCHAR"),
        &[],
    )?
    .into_iter()
    .map(|row| required(row.into_iter().next()))
    .collect()
}

pub(crate) fn result_cells(
    db: &Db,
    object: Option<&ObjectId>,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<Vec<ResultCellMetadata>> {
    let plain = vec![ResultCellMetadata::default(); result_columns.len()];
    let (table, sources) = match object {
        Some(object) => match DuckDbObject::parse(object)? {
            DuckDbObject::Entity(Entity::Table, table) => (table, result_columns),
            _ => return Ok(plain),
        },
        None => match source(db, sql, &result_columns)? {
            Some((table, shape)) => (table, shape.source_columns),
            None => return Ok(plain),
        },
    };
    let names = [table.schema.as_str(), table.name.as_str()];
    let rows = db.rows(
        &format!(
            "SELECT column_name, is_nullable, data_type FROM duckdb_columns() WHERE {HERE} AND schema_name = $1 AND table_name = $2 ORDER BY column_index"
        ),
        &names,
    )?;
    let columns = bounded(rows)?
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let name = required(values.next())?;
            let nullable = yes(values.next());
            let database_type = required(values.next())?;
            Ok(ResultCellColumn {
                name,
                nullable,
                boolean: database_type == "BOOLEAN",
                enum_choices: enum_choices(db, &database_type)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let edges = db.rows(&edges_sql("schema_name = $1 AND table_name = $2"), &names)?;
    let foreign_keys = bounded(edges)?
        .into_iter()
        .map(|row| {
            let pair = pair(row)?;
            Ok(ResultCellForeignKey {
                constraint: pair.constraint,
                column: pair.source_column,
                target: pair.target,
                target_column: pair.target_column,
                available: true,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let sources = exact_names(sources, columns.iter().map(|column| &column.name));
    Ok(ResultCellTable {
        table,
        columns,
        foreign_keys,
        object: &|table| table_id(table).0,
        qualified: &qualified,
    }
    .cells(&sources))
}

fn parameter(value: &Value) -> Result<Parameter<'_>> {
    Ok(match value {
        Value::Null => Parameter::Null,
        Value::Bool(value) => Parameter::Boolean(*value),
        Value::Integer(value) => Parameter::Integer(*value),
        Value::Real(value) => Parameter::Owned(real_text(*value)),
        Value::Binary(value) => Parameter::Bytes(value),
        Value::Text(value)
        | Value::Decimal(value)
        | Value::Date(value)
        | Value::Time(value)
        | Value::Timestamp(value)
        | Value::Uuid(value)
        | Value::Json(value) => Parameter::Text(value),
        Value::Deferred { .. } => return Err(invalid("Deferred values cannot be edited")),
        Value::DeferredFallback { .. } | Value::FallbackText { .. } | Value::Unavailable { .. } => {
            return Err(invalid("Fallback or unavailable values cannot be edited"));
        }
    })
}

fn apply(db: &mut Db, edit: &EditStatement) -> Result<u64> {
    let mut statement = single(db.link(), &edit.sql)?;
    if !EDIT_STATEMENTS.contains(&statement.statement_type()) {
        return Err(invalid(
            "Edit batches accept only INSERT, UPDATE, DELETE and MERGE",
        ));
    }
    for (position, value) in (1..).zip(&edit.params) {
        statement
            .bind(position, &parameter(value)?)
            .map_err(from_engine)?;
    }
    let affected = db.changed(statement)?;
    if edit
        .expected_rows
        .is_some_and(|expected| expected != affected)
    {
        return Err(DriverError::new(
            ErrorKind::Query,
            "Edit conflict: the original row has changed",
        ));
    }
    Ok(affected)
}

fn apply_all(db: &mut Db, stream: &mut EditStream) -> Result<Vec<u64>> {
    let mut affected_rows = Vec::new();
    while let Some(statements) = stream.blocking_next_rows()? {
        for edit in statements {
            let index = affected_rows.len();
            affected_rows.push(apply(db, &edit).map_err(|error| error.at_statement(index))?);
            stream.progress.advance();
        }
    }
    Ok(affected_rows)
}

pub(crate) fn apply_stream(db: &mut Db, mut stream: EditStream) -> Result<EditBatchSummary> {
    if db.in_transaction() {
        return Err(invalid(EDITS_NEED_NO_TRANSACTION));
    }
    db.begin(false)?;
    match apply_all(db, &mut stream) {
        Ok(affected_rows) => {
            db.end(true)?;
            Ok(EditBatchSummary { affected_rows })
        }
        Err(error) => {
            db.end(false)?;
            Err(error)
        }
    }
}
