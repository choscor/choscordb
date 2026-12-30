use choscordb_sqlite_counters::{StatementCounters, measure, quiet};
use rusqlite::{Connection, config::DbConfig};

fn database() -> Connection {
    let db = quiet(Connection::open_in_memory().unwrap()).unwrap();
    db.execute_batch(
        "CREATE TABLE c(id INTEGER PRIMARY KEY, city TEXT);
         CREATE TABLE o(id INTEGER PRIMARY KEY, customer INTEGER, total REAL);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100)
           INSERT INTO c SELECT i, 'city' || i % 4 FROM n;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
           INSERT INTO o SELECT i, i % 100 + 1, i FROM n;",
    )
    .unwrap();
    db
}

fn enabled(db: &Connection) -> bool {
    db.db_config(DbConfig::SQLITE_DBCONFIG_STMT_SCANSTATUS)
        .unwrap()
}

fn step<'a>(
    counters: &'a StatementCounters,
    text: &str,
) -> &'a choscordb_sqlite_counters::StepCounters {
    counters
        .steps
        .iter()
        .find(|step| step.text.contains(text))
        .unwrap_or_else(|| panic!("{counters:#?}"))
}

#[test]
fn each_step_reports_its_own_work() {
    let db = database();
    let counters = measure(
        &db,
        "SELECT city, sum(total), (SELECT count(*) FROM c x WHERE x.id > 90) FROM o JOIN c ON c.id = o.customer GROUP BY city ORDER BY 2",
    )
    .unwrap();
    let scan = step(&counters, "SCAN o");
    assert_eq!(
        (scan.loops, scan.rows),
        (Some(1), Some(5000)),
        "{counters:#?}"
    );
    let lookup = step(&counters, "SEARCH c ");
    assert_eq!((lookup.loops, lookup.rows), (Some(5000), Some(5000)));
    let inner = step(&counters, "SEARCH x");
    assert_eq!(inner.rows, Some(10));
    assert!(counters.steps.iter().any(|step| step.id == inner.parent));
    assert!(scan.cycles.unwrap() > 0 && counters.cycles >= scan.cycles.unwrap());
}

#[test]
fn counting_is_off_except_while_measuring() {
    let fresh = Connection::open_in_memory().unwrap();
    assert!(enabled(&fresh));
    let db = quiet(fresh).unwrap();
    assert!(!enabled(&db));
    measure(&db, "SELECT 1").unwrap();
    assert!(!enabled(&db));
    measure(&db, "SELECT * FROM missing").unwrap_err();
    assert!(!enabled(&db));
}

#[test]
fn an_older_open_statement_is_not_read_by_mistake() {
    let db = database();
    let mut older = db.prepare("SELECT * FROM o").unwrap();
    let mut rows = older.query([]).unwrap();
    rows.next().unwrap();
    let counters = measure(&db, "SELECT * FROM c").unwrap();
    assert_eq!(step(&counters, "SCAN c").rows, Some(100));
}
