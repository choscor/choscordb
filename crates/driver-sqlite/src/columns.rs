use choscordb_driver_api::{Column, DriverError, ErrorKind, Result};
use rusqlite::Statement;
use std::panic::{AssertUnwindSafe, catch_unwind};

pub(crate) fn columns(statement: &Statement<'_>, max_bytes: usize) -> Result<Vec<Column>> {
    catch_unwind(AssertUnwindSafe(|| read(statement, max_bytes))).unwrap_or_else(|_| {
        Err(DriverError::new(
            ErrorKind::Query,
            "A column name or a column type in this SQLite file is not UTF-8 text.",
        ))
    })
}

fn read(statement: &Statement<'_>, max_bytes: usize) -> Result<Vec<Column>> {
    let limit = || {
        DriverError::new(
            ErrorKind::ResourceLimit,
            "Result schema exceeds memory budget",
        )
    };
    let fixed = statement
        .column_count()
        .checked_mul(std::mem::size_of::<Column>())
        .and_then(|bytes| bytes.checked_add(std::mem::size_of::<Vec<Column>>()))
        .filter(|bytes| *bytes <= max_bytes)
        .ok_or_else(limit)?;
    statement.columns().try_fold(fixed, |bytes, column| {
        bytes
            .checked_add(column.name().len())
            .and_then(|bytes| bytes.checked_add(column.decl_type().unwrap_or("").len()))
            .filter(|bytes| *bytes <= max_bytes)
            .ok_or_else(limit)
    })?;
    Ok(statement
        .columns()
        .map(|column| Column {
            name: column.name().into(),
            database_type: column.decl_type().unwrap_or("").into(),
            precision: None,
            scale: None,
            timezone: None,
            nullable: None,
        })
        .collect())
}
