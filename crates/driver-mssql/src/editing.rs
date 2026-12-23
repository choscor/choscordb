use crate::catalog::{COLUMN_FROM, COLUMN_TYPE, bounded, column_type, required, yes};
use crate::error::invalid;
use crate::object::{Relation, SqlServerObject, qualified, relation, table_id};
use crate::session::{Db, text_parameter};
use choscordb_driver_api::{
    DriverError, EDITS_NEED_NO_TRANSACTION, EditBatchSummary, EditColumn, EditQueryTarget,
    EditStatement, EditStream, EditTarget, ErrorKind, ObjectId, Result, ResultCellColumn,
    ResultCellForeignKey, ResultCellMetadata, ResultCellTable, SimpleSelect, TableRef, Value,
    simple_select, tsql_edit_statement, tsql_simple_select,
};
use mssql_tds::datatypes::sqltypes::SqlType;

pub(crate) async fn inspect_target(db: &mut Db, object: &ObjectId) -> Result<EditTarget> {
    let table = relation(object)?;
    let name = qualified(&table);
    let mut target = EditTarget {
        qualified_name: name.clone(),
        parameter_style: "@P".into(),
        ..Default::default()
    };
    let editable = db
        .first(
            "SELECT 1 FROM sys.tables t WHERE t.object_id = OBJECT_ID(@P1) AND t.is_external = 0 AND t.temporal_type <> 1",
            &[&name],
        )
        .await?;
    if editable.is_none() {
        target.reason = "Only base tables can be edited".into();
        return Ok(target);
    }
    let rows = db
        .rows(
            format!(
                "SELECT c.name, {COLUMN_TYPE}, c.is_nullable, CASE WHEN c.is_identity = 1 OR c.is_computed = 1 OR c.system_type_id = 189 OR c.generated_always_type > 0 THEN 1 ELSE 0 END, CASE WHEN EXISTS (SELECT 1 FROM sys.indexes k JOIN sys.index_columns ic ON ic.object_id = k.object_id AND ic.index_id = k.index_id WHERE k.object_id = c.object_id AND k.is_primary_key = 1 AND ic.column_id = c.column_id AND ic.key_ordinal > 0) THEN 1 ELSE 0 END {COLUMN_FROM} WHERE c.object_id = OBJECT_ID(@P1) AND c.is_hidden = 0 ORDER BY c.column_id"
            ),
            &[&name],
        )
        .await?;
    for row in bounded(rows)? {
        let mut values = row.into_iter();
        let name = required(values.next())?;
        let database_type = column_type(&mut values)?.name;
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

async fn source(
    db: &mut Db,
    sql: &str,
    columns: &[String],
) -> Result<Option<(TableRef, SimpleSelect)>> {
    let Some(shape) = tsql_simple_select(sql).and_then(|sql| simple_select(&sql, columns)) else {
        return Ok(None);
    };
    if shape.table.starts_with('#') {
        return Ok(None);
    }
    let name = match &shape.schema {
        Some(schema) => qualified(&TableRef::new(schema, &shape.table)),
        None => crate::object::quote(&shape.table),
    };
    let row = db
        .first(
            "SELECT SCHEMA_NAME(o.schema_id), o.name FROM sys.objects o WHERE o.object_id = OBJECT_ID(@P1) AND o.type = 'U'",
            &[&name],
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut values = row.into_iter();
    let table = TableRef::new(required(values.next())?, required(values.next())?);
    Ok(Some((table, shape)))
}

fn exact_names(sources: Vec<String>, known: &[String]) -> Vec<String> {
    sources
        .into_iter()
        .map(|source| {
            if source.is_empty() || known.contains(&source) {
                return source;
            }
            let mut matches = known
                .iter()
                .filter(|name| name.to_lowercase() == source.to_lowercase());
            match (matches.next(), matches.next()) {
                (Some(only), None) => only.clone(),
                _ => source,
            }
        })
        .collect()
}

pub(crate) async fn inspect_query(
    db: &mut Db,
    sql: &str,
    columns: Vec<String>,
) -> Result<EditQueryTarget> {
    let Some((table, shape)) = source(db, sql, &columns).await? else {
        return Ok(EditQueryTarget::unproven());
    };
    let target = inspect_target(db, &table_id(&table)).await?;
    let known: Vec<String> = target
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    let sources = exact_names(shape.source_columns, &known);
    Ok(EditQueryTarget::resolve(target, sources, columns.len()))
}

pub(crate) async fn result_cells(
    db: &mut Db,
    object: Option<&ObjectId>,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<Vec<ResultCellMetadata>> {
    let plain = vec![ResultCellMetadata::default(); result_columns.len()];
    let (table, sources) = match object {
        Some(object) => match SqlServerObject::parse(object)? {
            SqlServerObject::Relation(table, Relation::Table) => (table, result_columns),
            _ => return Ok(plain),
        },
        None => match source(db, sql, &result_columns).await? {
            Some((table, shape)) => (table, shape.source_columns),
            None => return Ok(plain),
        },
    };
    let name = qualified(&table);
    let columns = bounded(
        db.rows(
            format!(
                "SELECT c.name, c.is_nullable, CASE WHEN c.system_type_id = 104 THEN 1 ELSE 0 END {COLUMN_FROM} WHERE c.object_id = OBJECT_ID(@P1) ORDER BY c.column_id"
            ),
            &[&name],
        )
        .await?,
    )?
    .into_iter()
    .map(|row| {
        let mut values = row.into_iter();
        Ok(ResultCellColumn {
            name: required(values.next())?,
            nullable: yes(values.next()),
            boolean: yes(values.next()),
            enum_choices: Vec::new(),
        })
    })
    .collect::<Result<Vec<_>>>()?;
    let foreign_keys = bounded(
        db.rows(
            "SELECT f.name, c.name, SCHEMA_NAME(r.schema_id), r.name, rc.name FROM sys.foreign_keys f JOIN sys.foreign_key_columns fc ON fc.constraint_object_id = f.object_id JOIN sys.columns c ON c.object_id = fc.parent_object_id AND c.column_id = fc.parent_column_id JOIN sys.tables r ON r.object_id = f.referenced_object_id JOIN sys.columns rc ON rc.object_id = fc.referenced_object_id AND rc.column_id = fc.referenced_column_id WHERE f.parent_object_id = OBJECT_ID(@P1) ORDER BY f.name, fc.constraint_column_id",
            &[&name],
        )
        .await?,
    )?
    .into_iter()
    .map(|row| {
        let mut values = row.into_iter();
        let mut next = || required(values.next());
        Ok(ResultCellForeignKey {
            constraint: next()?,
            column: next()?,
            target: TableRef::new(next()?, next()?),
            target_column: next()?,
            available: true,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    let known: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    Ok(ResultCellTable {
        table,
        columns,
        foreign_keys,
        object: &|table| table_id(table).0,
        qualified: &qualified,
    }
    .cells(&exact_names(sources, &known)))
}

fn bound_value(value: Value) -> Result<SqlType> {
    Ok(match value {
        Value::Null => text_parameter(None),
        Value::Bool(value) => SqlType::Bit(Some(value)),
        Value::Integer(value) => SqlType::BigInt(Some(value)),
        Value::Real(value) if value.is_finite() => SqlType::Float(Some(value)),
        Value::Real(_) | Value::Deferred { .. } => {
            return Err(invalid("Deferred or nonfinite values cannot be edited"));
        }
        Value::DeferredFallback { .. } | Value::FallbackText { .. } | Value::Unavailable { .. } => {
            return Err(invalid("Fallback or unavailable values cannot be edited"));
        }
        Value::Binary(value) => SqlType::VarBinaryMax(Some(value)),
        Value::Text(value)
        | Value::Decimal(value)
        | Value::Date(value)
        | Value::Time(value)
        | Value::Timestamp(value)
        | Value::Uuid(value)
        | Value::Json(value) => text_parameter(Some(&value)),
    })
}

async fn apply(db: &mut Db, edit: EditStatement) -> Result<u64> {
    if !tsql_edit_statement(&edit.sql) {
        return Err(invalid(
            "Edit batches accept only INSERT, UPDATE, DELETE and MERGE",
        ));
    }
    let params = edit
        .params
        .into_iter()
        .map(bound_value)
        .collect::<Result<Vec<_>>>()?;
    let sql = format!(
        "SET DATEFORMAT ymd; {}; SELECT @@ROWCOUNT",
        edit.sql.trim_end().trim_end_matches(';')
    );
    let affected = db
        .typed_rows(sql, params)
        .await?
        .pop()
        .and_then(|row| row.into_iter().next().flatten())
        .and_then(|count| count.parse().ok())
        .ok_or_else(|| {
            DriverError::new(
                ErrorKind::Internal,
                "SQL Server did not report the number of changed rows",
            )
        })?;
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

pub(crate) async fn apply_stream(db: &mut Db, mut stream: EditStream) -> Result<EditBatchSummary> {
    if db.in_transaction() {
        return Err(invalid(EDITS_NEED_NO_TRANSACTION));
    }
    db.run("BEGIN TRANSACTION").await?;
    let result = async {
        let mut affected_rows = Vec::new();
        while let Some(statements) = stream.next_rows().await? {
            for edit in statements {
                let index = affected_rows.len();
                let affected = apply(db, edit)
                    .await
                    .map_err(|failure| failure.at_statement(index))?;
                affected_rows.push(affected);
                stream.progress.advance();
            }
        }
        Ok(EditBatchSummary { affected_rows })
    }
    .await;
    match result {
        Ok(summary) => {
            db.run("COMMIT").await?;
            Ok(summary)
        }
        Err(failure) => {
            db.rearm();
            db.run(ROLLBACK).await?;
            Err(failure)
        }
    }
}

pub(crate) const ROLLBACK: &str = "IF @@TRANCOUNT > 0 ROLLBACK";
