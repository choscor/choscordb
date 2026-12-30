#[expect(
    unsafe_code,
    reason = "SQLite reports its step counters only through its C API; this module is their only reader"
)]
mod ffi;

use rusqlite::{Connection, Result, config::DbConfig};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct StepCounters {
    pub id: i32,
    pub parent: i32,
    pub text: String,
    pub estimated_rows: Option<f64>,
    pub loops: Option<i64>,
    pub rows: Option<i64>,
    pub cycles: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatementCounters {
    pub steps: Vec<StepCounters>,
    pub cycles: i64,
    pub elapsed: Duration,
}

fn count(db: &Connection, enabled: bool) -> Result<()> {
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_STMT_SCANSTATUS, enabled)
        .map(drop)
}

pub fn quiet(db: Connection) -> Result<Connection> {
    count(&db, false)?;
    Ok(db)
}

fn run(db: &Connection, sql: &str) -> Result<StatementCounters> {
    let mut statement = db.prepare(sql)?;
    let started = Instant::now();
    let mut rows = statement.query([])?;
    while rows.next()?.is_some() {}
    let elapsed = started.elapsed();
    drop(rows);
    let (steps, cycles) = ffi::counters(db, &statement);
    Ok(StatementCounters {
        steps,
        cycles,
        elapsed,
    })
}

pub fn measure(db: &Connection, sql: &str) -> Result<StatementCounters> {
    count(db, true)?;
    let counters = run(db, sql);
    count(db, false)?;
    counters
}
