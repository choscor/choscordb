use crate::catalog::required;
use crate::copy::current_database;
use crate::error::invalid;
use crate::object::quote;
use crate::session::Db;
use choscordb_driver_api::{EDITS_NEED_NO_TRANSACTION, Result};
use std::path::Path;

const SOURCE: &str = "choscordb_restore";

fn names(db: &Db, sql: &str, database: &str) -> Result<Vec<Vec<String>>> {
    db.rows(sql, &[database])?
        .into_iter()
        .map(|row| row.into_iter().map(|value| required(Some(value))).collect())
        .collect()
}

fn drop_each(db: &mut Db, kind: &str, database: &str, sql: &str) -> Result<()> {
    for name in names(db, sql, database)? {
        drop_object(db, kind, database, &name)?;
    }
    Ok(())
}

fn drop_object(db: &mut Db, kind: &str, database: &str, name: &[String]) -> Result<()> {
    let path: Vec<String> = std::iter::once(quote(database))
        .chain(name.iter().map(|part| quote(part)))
        .collect();
    db.run(&format!("DROP {kind} {}", path.join(".")))
}

fn drop_tables(db: &mut Db, database: &str) -> Result<()> {
    let mut tables = names(
        db,
        "SELECT schema_name, table_name FROM duckdb_tables() WHERE database_name = $1 AND NOT internal",
        database,
    )?;
    let mut references = names(
        db,
        "SELECT schema_name, referenced_table, table_name FROM duckdb_constraints() WHERE database_name = $1 AND constraint_type = 'FOREIGN KEY' AND referenced_table <> table_name",
        database,
    )?;
    while !tables.is_empty() {
        let (kept, free): (Vec<_>, Vec<_>) = tables
            .into_iter()
            .partition(|table| references.iter().any(|link| link.starts_with(table)));
        if free.is_empty() {
            return Err(invalid(
                "The tables of this database refer to each other, so ChoscorDB cannot replace them.",
            ));
        }
        for table in &free {
            drop_object(db, "TABLE", database, table)?;
        }
        references.retain(|link| {
            !free
                .iter()
                .any(|table| table.first() == link.first() && table.get(1) == link.get(2))
        });
        tables = kept;
    }
    Ok(())
}

fn replace_objects(db: &mut Db, database: &str) -> Result<()> {
    drop_each(
        db,
        "VIEW",
        database,
        "SELECT schema_name, view_name FROM duckdb_views() WHERE database_name = $1 AND NOT internal",
    )?;
    drop_tables(db, database)?;
    drop_each(
        db,
        "SEQUENCE",
        database,
        "SELECT schema_name, sequence_name FROM duckdb_sequences() WHERE database_name = $1",
    )?;
    drop_each(
        db,
        "TYPE",
        database,
        "SELECT schema_name, type_name FROM duckdb_types() WHERE database_name = $1 AND NOT internal",
    )?;
    for (kind, function) in [("MACRO", "macro"), ("MACRO TABLE", "table_macro")] {
        drop_each(
            db,
            kind,
            database,
            &format!(
                "SELECT DISTINCT schema_name, function_name FROM duckdb_functions() WHERE database_name = $1 AND NOT internal AND function_type = '{function}'"
            ),
        )?;
    }
    drop_each(
        db,
        "SCHEMA",
        database,
        "SELECT schema_name FROM duckdb_schemas() WHERE database_name = $1 AND NOT internal AND schema_name <> 'main'",
    )?;
    db.run(&format!(
        "COPY FROM DATABASE {SOURCE} TO {}",
        quote(database)
    ))
}

pub(crate) fn restore_database(db: &mut Db, file: &Path) -> Result<()> {
    if db.in_transaction() {
        return Err(invalid(EDITS_NEED_NO_TRANSACTION));
    }
    let path = file
        .to_str()
        .ok_or_else(|| invalid("The backup path must be UTF-8 text."))?;
    let database = current_database(db)?;
    db.run(&format!(
        "ATTACH '{}' AS {SOURCE} (READ_ONLY)",
        path.replace('\'', "''")
    ))?;
    let restored = db
        .begin(false)
        .and_then(|()| match replace_objects(db, &database) {
            Ok(()) => db.end(true),
            Err(error) => {
                db.end(false)?;
                Err(error)
            }
        });
    let detached = db.run(&format!("DETACH {SOURCE}"));
    restored.and(detached)
}
