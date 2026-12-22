use crate::{Flavor, catalog_rows, error, id, normalize, parse_table, quote};
use choscordb_driver_api::*;
use mysql_async::{Conn, prelude::Queryable};

type ForeignKeyCatalogRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

async fn only_duplicates_skipped(
    tx: &mut mysql_async::Transaction<'_>,
    affected: u64,
) -> Result<()> {
    const DUPLICATE_KEY: u32 = 1062;
    let warnings: Vec<(String, u32, String)> = catalog_rows::rows(tx.query("SHOW WARNINGS").await)?;
    match warnings
        .into_iter()
        .find(|(_, code, _)| affected > 0 || *code != DUPLICATE_KEY)
    {
        None => Ok(()),
        Some((_, _, message)) => Err(error(ErrorKind::Query, &message)),
    }
}

pub(crate) async fn inspect_target(
    conn: &mut Conn,
    flavor: Flavor,
    object: &ObjectId,
) -> Result<EditTarget> {
    let (database, table) = parse_table(object)?;
    let mut target = EditTarget {
        qualified_name: format!("{}.{}", quote(&database), quote(&table)),
        parameter_style: "?".into(),
        ..Default::default()
    };
    let kind: Option<(String, Option<String>)> = catalog_rows::row(conn.exec_first(
        "SELECT TABLE_TYPE, ENGINE FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?",
        (&database, &table),
    ).await)?;
    if !kind.is_some_and(|(kind, engine)| {
        flavor.base_table(&kind) && engine.as_deref() == Some("InnoDB")
    }) {
        target.reason = "Only transactional InnoDB base tables can be edited".into();
        return Ok(target);
    }
    let columns: Vec<(String, String, String, String, String)> = catalog_rows::rows(conn.exec(
        "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, EXTRA, COLUMN_KEY FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? AND COALESCE(GENERATION_EXPRESSION, '') NOT IN ('ROW START', 'ROW END') ORDER BY ORDINAL_POSITION",
        (&database, &table),
    ).await)?;
    for (name, database_type, nullable, extra, key) in columns {
        let key = key == "PRI";
        if key {
            target.key_columns.push(name.clone());
        }
        target.columns.push(EditColumn {
            name,
            database_type,
            nullable: nullable == "YES",
            generated: extra.contains("VIRTUAL GENERATED") || extra.contains("STORED GENERATED"),
            key,
        });
    }
    if target.key_columns.is_empty() {
        target.reason = "No stable primary key; inserts only".into();
    }
    Ok(target)
}

fn query_shape(sql: &str, columns: &[String]) -> Option<SimpleSelect> {
    let mut translated = String::new();
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' | '"' | '#' => return None,
            '`' => {
                translated.push('"');
                loop {
                    match chars.next()? {
                        '`' if chars.peek() == Some(&'`') => {
                            chars.next();
                            translated.push('`');
                        }
                        '`' => {
                            translated.push('"');
                            break;
                        }
                        '"' => translated.push_str("\"\""),
                        c => translated.push(c),
                    }
                }
            }
            '\'' => {
                translated.push(ch);
                loop {
                    let ch = chars.next()?;
                    if ch == '\\' {
                        return None;
                    }
                    translated.push(ch);
                    if ch == '\'' {
                        if chars.peek() == Some(&'\'') {
                            translated.push(chars.next()?);
                        } else {
                            break;
                        }
                    }
                }
            }
            c => translated.push(c),
        }
    }
    simple_select(&translated, columns)
}

pub(crate) async fn inspect_query(
    conn: &mut Conn,
    flavor: Flavor,
    sql: &str,
    columns: Vec<String>,
) -> Result<EditQueryTarget> {
    let Some(shape) = query_shape(sql, &columns) else {
        return Ok(EditQueryTarget::unproven());
    };
    let database = match shape.schema {
        Some(database) => database,
        None => catalog_rows::row(conn.query_first("SELECT DATABASE()").await)?
            .flatten()
            .ok_or_else(|| error(ErrorKind::Query, "No MySQL database selected"))?,
    };
    let target = inspect_target(conn, flavor, &id(&[&database, &shape.table])).await?;
    Ok(EditQueryTarget::resolve(
        target,
        shape.source_columns,
        columns.len(),
    ))
}
fn enum_labels(database_type: &str) -> Option<Vec<String>> {
    let mut text = database_type
        .strip_prefix("enum(")?
        .strip_suffix(')')?
        .chars()
        .peekable();
    let mut labels = Vec::new();
    loop {
        if text.next()? != '\'' {
            return None;
        }
        let mut label = String::new();
        loop {
            match text.next()? {
                '\'' if text.peek() == Some(&'\'') => {
                    text.next();
                    label.push('\'');
                }
                '\'' => break,
                '\\' => return None,
                ch => label.push(ch),
            }
        }
        labels.push(label);
        match text.next() {
            Some(',') => continue,
            None => return Some(labels),
            _ => return None,
        }
    }
}
pub(crate) async fn result_cells(
    conn: &mut Conn,
    flavor: Flavor,
    object: Option<&ObjectId>,
    sql: &str,
    result_columns: Vec<String>,
) -> Result<Vec<ResultCellMetadata>> {
    let output = vec![ResultCellMetadata::default(); result_columns.len()];
    let (database, table, sources) = if let Some(object) = object {
        let (database, table) = parse_table(object)?;
        (database, table, result_columns.clone())
    } else {
        let Some(shape) = query_shape(sql, &result_columns) else {
            return Ok(output);
        };
        let database = match shape.schema {
            Some(name) => name,
            None => match catalog_rows::row(conn.query_first("SELECT DATABASE()").await)? {
                Some(Some(name)) => name,
                _ => return Ok(output),
            },
        };
        (database, shape.table, shape.source_columns)
    };
    let kind: Option<String> = catalog_rows::row(conn.exec_first("SELECT TABLE_TYPE FROM information_schema.TABLES WHERE TABLE_SCHEMA=? AND TABLE_NAME=?", (&database, &table)).await)?;
    if !kind.is_some_and(|kind| flavor.base_table(&kind)) {
        return Ok(output);
    }
    let columns: Vec<(String,String,String,String)> = catalog_rows::rows(conn.exec("SELECT COLUMN_NAME, DATA_TYPE, COLUMN_TYPE, IS_NULLABLE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=? AND TABLE_NAME=? ORDER BY ORDINAL_POSITION LIMIT 10001", (&database, &table)).await)?;
    if columns.len() > 10_000 {
        return Err(error(
            ErrorKind::ResourceLimit,
            "MySQL metadata exceeds the display limit",
        ));
    }
    if columns
        .iter()
        .map(|(name, kind, definition, nullable)| {
            name.len() + kind.len() + definition.len() + nullable.len()
        })
        .sum::<usize>()
        > 1024 * 1024
    {
        return Err(error(
            ErrorKind::ResourceLimit,
            "MySQL metadata exceeds the display limit",
        ));
    }
    let fk_rows: Vec<ForeignKeyCatalogRow> = catalog_rows::rows(conn.exec("SELECT k.CONSTRAINT_NAME, k.COLUMN_NAME, k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME, t.TABLE_TYPE, tc.COLUMN_NAME FROM information_schema.KEY_COLUMN_USAGE k LEFT JOIN information_schema.TABLES t ON t.TABLE_SCHEMA=k.REFERENCED_TABLE_SCHEMA AND t.TABLE_NAME=k.REFERENCED_TABLE_NAME LEFT JOIN information_schema.COLUMNS tc ON tc.TABLE_SCHEMA=k.REFERENCED_TABLE_SCHEMA AND tc.TABLE_NAME=k.REFERENCED_TABLE_NAME AND tc.COLUMN_NAME=k.REFERENCED_COLUMN_NAME WHERE k.TABLE_SCHEMA=? AND k.TABLE_NAME=? AND k.REFERENCED_TABLE_NAME IS NOT NULL ORDER BY k.CONSTRAINT_NAME,k.ORDINAL_POSITION LIMIT 10001", (&database, &table)).await)?;
    if fk_rows.len() > 10_000 {
        return Err(error(
            ErrorKind::ResourceLimit,
            "MySQL metadata exceeds the display limit",
        ));
    }
    if fk_rows
        .iter()
        .map(|(constraint, source, schema, table, column, kind, found)| {
            constraint.len()
                + source.len()
                + schema.len()
                + table.len()
                + column.len()
                + kind.as_ref().map_or(0, String::len)
                + found.as_ref().map_or(0, String::len)
        })
        .sum::<usize>()
        > 1024 * 1024
    {
        return Err(error(
            ErrorKind::ResourceLimit,
            "MySQL metadata exceeds the display limit",
        ));
    }
    Ok(ResultCellTable {
        table: TableRef::new(database, table),
        columns: columns
            .into_iter()
            .map(
                |(name, data_type, column_type, nullable)| ResultCellColumn {
                    name,
                    nullable: nullable == "YES",
                    boolean: false,
                    enum_choices: (data_type == "enum")
                        .then(|| enum_labels(&column_type))
                        .flatten()
                        .unwrap_or_default(),
                },
            )
            .collect(),
        foreign_keys: fk_rows
            .into_iter()
            .map(
                |(constraint, column, schema, table, target_column, kind, found)| {
                    ResultCellForeignKey {
                        constraint,
                        column,
                        target: TableRef::new(schema, table),
                        target_column,
                        available: kind.is_some_and(|kind| flavor.base_table(&kind))
                            && found.is_some(),
                    }
                },
            )
            .collect(),
        object: &|table| id(&[&table.schema, &table.name]).0,
        qualified: &|table| format!("{}.{}", quote(&table.schema), quote(&table.name)),
    }
    .cells(&sources))
}

fn bound_value(value: Value) -> Result<mysql_async::Value> {
    use mysql_async::Value as M;
    Ok(match value {
        Value::Null => M::NULL,
        Value::Bool(value) => M::Int(i64::from(value)),
        Value::Integer(value) => M::Int(value),
        Value::Real(value) if value.is_finite() => M::Double(value),
        Value::Real(_) | Value::Deferred { .. } => {
            return Err(error(
                ErrorKind::InvalidInput,
                "Deferred or nonfinite values cannot be edited",
            ));
        }
        Value::DeferredFallback { .. } | Value::FallbackText { .. } | Value::Unavailable { .. } => {
            return Err(error(
                ErrorKind::InvalidInput,
                "Fallback or unavailable values cannot be edited",
            ));
        }
        Value::Binary(value) => M::Bytes(value),
        Value::Text(value)
        | Value::Decimal(value)
        | Value::Date(value)
        | Value::Time(value)
        | Value::Timestamp(value)
        | Value::Uuid(value)
        | Value::Json(value) => M::Bytes(value.into_bytes()),
    })
}

fn edit_statement(edit: EditStatement) -> Result<(String, Vec<mysql_async::Value>, Option<u64>)> {
    if !edit.sql.split_whitespace().next().is_some_and(|word| {
        ["INSERT", "REPLACE", "UPDATE", "DELETE"]
            .iter()
            .any(|allowed| word.eq_ignore_ascii_case(allowed))
    }) {
        return Err(error(
            ErrorKind::InvalidInput,
            "Edit batches accept only INSERT, REPLACE, UPDATE, and DELETE",
        ));
    }
    let params = edit
        .params
        .into_iter()
        .map(bound_value)
        .collect::<Result<Vec<_>>>()?;
    Ok((edit.sql, params, edit.expected_rows))
}

type Prepared = Option<(String, mysql_async::Statement)>;

async fn close(tx: &mut mysql_async::Transaction<'_>, prepared: Prepared) -> Result<()> {
    match prepared {
        Some((_, statement)) => tx.close(statement).await.map_err(normalize),
        None => Ok(()),
    }
}

async fn prepare(
    tx: &mut mysql_async::Transaction<'_>,
    prepared: &mut Prepared,
    sql: String,
) -> Result<mysql_async::Statement> {
    let statement = match prepared.take() {
        Some((used, statement)) if used == sql => statement,
        used => {
            close(tx, used).await?;
            tx.prep(sql.as_str()).await.map_err(normalize)?
        }
    };
    *prepared = Some((sql, statement.clone()));
    Ok(statement)
}

async fn require_no_transaction(conn: &mut Conn) -> Result<()> {
    let autocommit: Option<u8> =
        catalog_rows::row(conn.query_first("SELECT @@session.autocommit").await)?;
    if crate::transaction_active(conn).unwrap_or(false) || autocommit != Some(1) {
        return Err(error(
            ErrorKind::InvalidInput,
            choscordb_driver_api::EDITS_NEED_NO_TRANSACTION,
        ));
    }
    Ok(())
}

pub(crate) async fn apply_stream(
    conn: &mut Conn,
    mut stream: EditStream,
) -> Result<EditBatchSummary> {
    require_no_transaction(conn).await?;
    let mut tx = conn
        .start_transaction(mysql_async::TxOpts::default())
        .await
        .map_err(normalize)?;
    let mut prepared: Prepared = None;
    let result = async {
        let mut affected_rows = Vec::new();
        while let Some(statements) = stream.next_rows().await? {
            for edit in statements {
                let index = affected_rows.len();
                let (sql, params, expected) =
                    edit_statement(edit).map_err(|failure| failure.at_statement(index))?;
                let ignores_duplicates = mysql_ignores_duplicates(&sql);
                let statement = prepare(&mut tx, &mut prepared, sql)
                    .await
                    .map_err(|failure| failure.at_statement(index))?;
                tx.exec_drop(statement, mysql_async::Params::Positional(params))
                    .await
                    .map_err(|failure| normalize(failure).at_statement(index))?;
                let count = tx.affected_rows();
                if ignores_duplicates && tx.get_warnings() > 0 {
                    only_duplicates_skipped(&mut tx, count)
                        .await
                        .map_err(|failure| failure.at_statement(index))?;
                }
                if expected.is_some_and(|expected| expected != count) {
                    return Err(error(
                        ErrorKind::Query,
                        "Edit conflict: the original row has changed",
                    )
                    .at_statement(index));
                }
                affected_rows.push(count);
                stream.progress.advance();
            }
        }
        Ok(EditBatchSummary { affected_rows })
    }
    .await;
    let closed = close(&mut tx, prepared).await;
    match result.and_then(|summary| closed.map(|()| summary)) {
        Ok(summary) => {
            tx.commit().await.map_err(normalize)?;
            Ok(summary)
        }
        Err(failure) => {
            tx.rollback().await.map_err(normalize)?;
            Err(failure)
        }
    }
}
