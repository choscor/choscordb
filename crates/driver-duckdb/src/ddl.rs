use crate::catalog::{HERE, bounded, required};
use crate::error::stale;
use crate::object::{DuckDbObject, Entity, Member, qualified, quote};
use crate::session::Db;
use choscordb_driver_api::{DriverError, ErrorKind, ObjectId, Result, TableRef};

const MAX_DDL: usize = 8 * 1024 * 1024;

fn unavailable() -> DriverError {
    DriverError::new(
        ErrorKind::Unsupported,
        "DDL is unavailable for this DuckDB object",
    )
}

fn terminated(sql: &str) -> String {
    format!("{};", sql.trim_end().trim_end_matches(';'))
}

fn one_column_a_line(sql: &str) -> String {
    let mut laid_out = String::with_capacity(sql.len() + 64);
    let mut depth = 0_usize;
    let mut quote = None;
    let mut after_break = false;
    for character in sql.chars() {
        if after_break && character == ' ' {
            continue;
        }
        after_break = false;
        match (quote, character) {
            (Some(open), _) => {
                if character == open {
                    quote = None;
                }
            }
            (None, '\'' | '"') => quote = Some(character),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 && character == ')' {
                    laid_out.push('\n');
                }
            }
            _ => {}
        }
        laid_out.push(character);
        if quote.is_none() && depth == 1 && matches!(character, '(' | ',') {
            laid_out.push_str("\n  ");
            after_break = true;
        }
    }
    laid_out
}

pub(crate) fn object_ddl(db: &Db, object: &ObjectId) -> Result<String> {
    let ddl = match DuckDbObject::parse(object)? {
        DuckDbObject::Entity(Entity::Table, table) => table_ddl(db, &table)?,
        DuckDbObject::Entity(Entity::Type, name) => type_ddl(db, &name)?,
        DuckDbObject::Entity(Entity::Macro, name) => macro_ddl(db, &name)?,
        DuckDbObject::Entity(entity, name) => stored(db, entity, &name)?,
        DuckDbObject::Member(Member::Trigger, table, name) => trigger_ddl(db, &table, &name)?,
        DuckDbObject::Member(
            member @ (Member::PrimaryKey | Member::ForeignKey | Member::UniqueKey | Member::Check),
            table,
            name,
        ) => constraint_ddl(db, member, &table, &name)?,
        DuckDbObject::Schema(_) | DuckDbObject::Group(..) | DuckDbObject::Member(..) => {
            return Err(unavailable());
        }
    };
    if ddl.len() > MAX_DDL {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "The object DDL exceeds the display limit",
        ));
    }
    Ok(ddl)
}

fn stored(db: &Db, entity: Entity, name: &TableRef) -> Result<String> {
    let (source, column) = match entity {
        Entity::Table => ("duckdb_tables()", "table_name"),
        Entity::View => ("duckdb_views()", "view_name"),
        Entity::Index => ("duckdb_indexes()", "index_name"),
        Entity::Sequence => ("duckdb_sequences()", "sequence_name"),
        Entity::Type | Entity::Macro => return Err(unavailable()),
    };
    let row = db
        .first(
            &format!(
                "SELECT sql FROM {source} WHERE {HERE} AND schema_name = $1 AND {column} = $2"
            ),
            &[&name.schema, &name.name],
        )?
        .ok_or_else(|| stale("object"))?;
    Ok(terminated(&required(row.into_iter().next())?))
}

fn table_ddl(db: &Db, table: &TableRef) -> Result<String> {
    let mut parts = vec![one_column_a_line(&stored(db, Entity::Table, table)?)];
    let names = [table.schema.as_str(), table.name.as_str()];
    let of_table = format!("{HERE} AND schema_name = $1 AND table_name = $2");
    for source in [
        format!("SELECT sql FROM duckdb_indexes() WHERE {of_table} ORDER BY index_name"),
        format!("SELECT sql FROM duckdb_triggers() WHERE {of_table} ORDER BY trigger_name"),
    ] {
        for row in bounded(db.rows(&source, &names)?)? {
            parts.push(terminated(&required(row.into_iter().next())?));
        }
    }
    let literal = |text: String| format!("'{}'", text.replace('\'', "''"));
    let comment = db.first(
        &format!("SELECT comment FROM duckdb_tables() WHERE {of_table}"),
        &names,
    )?;
    if let Some(text) = comment.and_then(|row| row.into_iter().next().flatten()) {
        parts.push(format!(
            "COMMENT ON TABLE {} IS {};",
            qualified(table),
            literal(text)
        ));
    }
    let comments = db.rows(
        &format!(
            "SELECT column_name, comment FROM duckdb_columns() WHERE {of_table} AND comment IS NOT NULL ORDER BY column_index"
        ),
        &names,
    )?;
    for row in bounded(comments)? {
        let mut values = row.into_iter();
        parts.push(format!(
            "COMMENT ON COLUMN {}.{} IS {};",
            qualified(table),
            quote(&required(values.next())?),
            literal(required(values.next())?)
        ));
    }
    Ok(parts.join("\n"))
}

fn type_ddl(db: &Db, name: &TableRef) -> Result<String> {
    let row = db
        .first(
            &format!(
                "SELECT logical_type, array_to_string(list_transform(labels, lambda label: '''' || replace(label, '''', '''''') || ''''), ', ') FROM duckdb_types() WHERE {HERE} AND schema_name = $1 AND type_name = $2"
            ),
            &[&name.schema, &name.name],
        )?
        .ok_or_else(|| stale("type"))?;
    let mut values = row.into_iter();
    let base = required(values.next())?;
    let definition = match (base.as_str(), values.next().flatten()) {
        ("ENUM", Some(labels)) => format!("ENUM ({labels})"),
        ("STRUCT" | "MAP" | "LIST" | "UNION" | "ARRAY" | "DECIMAL", _) => {
            let described = db
                .first(&format!("SELECT typeof(NULL::{})", qualified(name)), &[])?
                .ok_or_else(|| stale("type"))?;
            required(described.into_iter().next())?
        }
        _ => base,
    };
    Ok(format!("CREATE TYPE {} AS {definition};", qualified(name)))
}

fn macro_ddl(db: &Db, name: &TableRef) -> Result<String> {
    let rows = bounded(db.rows(
        &format!(
            "SELECT array_to_string(parameters, ', '), function_type, macro_definition FROM duckdb_functions() WHERE {HERE} AND schema_name = $1 AND function_name = $2 AND function_type IN ('macro', 'table_macro') ORDER BY len(parameters)"
        ),
        &[&name.schema, &name.name],
    )?)?;
    if rows.is_empty() {
        return Err(stale("macro"));
    }
    let overloads = rows
        .into_iter()
        .map(|row| {
            let mut values = row.into_iter();
            let parameters = values.next().flatten().unwrap_or_default();
            let table = values.next().flatten().as_deref() == Some("table_macro");
            let body = required(values.next())?;
            Ok(format!(
                "({parameters}) AS {}{body}",
                if table { "TABLE " } else { "" }
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(format!(
        "CREATE MACRO {}{};",
        qualified(name),
        overloads.join(",\n  ")
    ))
}

fn trigger_ddl(db: &Db, table: &TableRef, name: &str) -> Result<String> {
    let row = db
        .first(
            &format!(
                "SELECT sql FROM duckdb_triggers() WHERE {HERE} AND schema_name = $1 AND table_name = $2 AND trigger_name = $3"
            ),
            &[&table.schema, &table.name, name],
        )?
        .ok_or_else(|| stale("trigger"))?;
    Ok(terminated(&required(row.into_iter().next())?))
}

fn constraint_ddl(db: &Db, member: Member, table: &TableRef, name: &str) -> Result<String> {
    let rows = db.rows(
        &format!(
            "SELECT constraint_type, constraint_text FROM duckdb_constraints() WHERE {HERE} AND schema_name = $1 AND table_name = $2 AND constraint_name = $3"
        ),
        &[&table.schema, &table.name, name],
    )?;
    for row in rows {
        let mut values = row.into_iter();
        if Member::from_constraint(&required(values.next())?) == Some(member) {
            return Ok(format!(
                "ALTER TABLE {} ADD CONSTRAINT {} {};",
                qualified(table),
                quote(name),
                required(values.next())?
            ));
        }
    }
    Err(stale("constraint"))
}

#[cfg(test)]
mod tests {
    use super::one_column_a_line;

    #[test]
    fn a_table_shows_one_column_a_line_and_keeps_quoted_and_nested_text() {
        assert_eq!(
            one_column_a_line(
                "CREATE TABLE \"a(b\"(id BIGINT, price DECIMAL(10,2) DEFAULT('it''s, (1'), state ENUM('x', 'y'), items STRUCT(sku VARCHAR, qty INTEGER)[], CHECK((id > 0)));"
            ),
            "CREATE TABLE \"a(b\"(\n  id BIGINT,\n  price DECIMAL(10,2) DEFAULT('it''s, (1'),\n  state ENUM('x', 'y'),\n  items STRUCT(sku VARCHAR, qty INTEGER)[],\n  CHECK((id > 0))\n);"
        );
    }
}
