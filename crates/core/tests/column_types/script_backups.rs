use crate::catalog::catalog;
use crate::copies::{backup_database, rows, run, wait, wait_within};
use crate::shown;
use choscordb_core::{BackupDirection, BackupRequest, Engine, EngineConfig, Event};
use choscordb_driver_api::ConnectionId;
use std::path::Path;
use std::time::Duration;

const JOB_LIMIT: Duration = Duration::from_secs(300);

struct Database {
    product: &'static str,
    engine: Engine,
    connection: ConnectionId,
    folder: tempfile::TempDir,
}

fn open(product: &'static str) -> Database {
    let fixture = backup_database(product);
    let id = fixture.driver.id();
    let mut engine = Engine::new(EngineConfig::default(), vec![fixture.driver]).unwrap();
    let connection = engine.connect(id, fixture.options).unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    })
    .unwrap();
    Database {
        product,
        engine,
        connection,
        folder: tempfile::tempdir().unwrap(),
    }
}

impl Database {
    fn run(&mut self, sql: &str) {
        run(&mut self.engine, self.connection, sql).unwrap();
    }

    fn read(&mut self, sql: &str) -> Vec<String> {
        let rows = rows(&mut self.engine, self.connection, sql);
        let rows = rows.unwrap_or_else(|problem| panic!("{problem}"));
        rows.iter()
            .map(|row| format!("{:?}", row.iter().map(shown).collect::<Vec<_>>()))
            .collect()
    }

    fn job(&mut self, direction: BackupDirection, name: &str) -> Result<Vec<String>, String> {
        let file = self.folder.path().join(name);
        let codes: &[String] = match direction {
            BackupDirection::Backup => &["leave_out".to_owned()],
            BackupDirection::Restore => &[],
        };
        let request = BackupRequest::new(direction, file.to_str().unwrap(), "", codes)?;
        let run = self.engine.start_backup(self.connection, request);
        let run = run.map_err(|error| error.to_string())?;
        let mut output = Vec::new();
        loop {
            match wait_within(&mut self.engine, JOB_LIMIT, |event| {
                matches!(
                    event,
                    Event::BackupOutput { .. }
                        | Event::BackupFinished { .. }
                        | Event::BackupFailed { .. }
                )
            })? {
                Event::BackupOutput { line, .. } => output.push(line),
                Event::BackupFailed { run: done, error } if done == run => {
                    return Err(error.message);
                }
                _ => return Ok(output),
            }
        }
    }

    fn empty(&mut self) {
        match self.product {
            "oracle" => self.run(EMPTY_ORACLE),
            product => {
                self.engine.disconnect(self.connection).unwrap();
                wait(&mut self.engine, |event| {
                    matches!(event, Event::Disconnected { .. })
                })
                .unwrap();
                let Database {
                    engine, connection, ..
                } = open(product);
                self.engine = engine;
                self.connection = connection;
            }
        }
    }
}

const EMPTY_ORACLE: &str = "BEGIN FOR o IN (SELECT object_type, object_name FROM user_objects WHERE object_type IN ('MATERIALIZED VIEW', 'VIEW', 'SYNONYM', 'PROCEDURE', 'FUNCTION', 'PACKAGE') ORDER BY 1) LOOP EXECUTE IMMEDIATE 'DROP ' || o.object_type || ' \"' || o.object_name || '\"'; END LOOP; FOR o IN (SELECT table_name FROM user_tables WHERE nested = 'NO') LOOP EXECUTE IMMEDIATE 'DROP TABLE \"' || o.table_name || '\" CASCADE CONSTRAINTS PURGE'; END LOOP; FOR o IN (SELECT object_type, object_name FROM user_objects WHERE object_type = 'SEQUENCE' AND generated = 'N') LOOP EXECUTE IMMEDIATE 'DROP SEQUENCE \"' || o.object_name || '\"'; END LOOP; FOR o IN (SELECT object_name FROM user_objects WHERE object_type = 'TYPE') LOOP EXECUTE IMMEDIATE 'DROP TYPE \"' || o.object_name || '\" FORCE'; END LOOP; END;";

fn head(folder: &Path, name: &str) -> serde_json::Value {
    let file = std::fs::File::open(folder.join(name)).unwrap();
    let lines = std::io::BufReader::new(flate2::read::GzDecoder::new(file));
    let first = std::io::BufRead::lines(lines).next().unwrap().unwrap();
    serde_json::from_str(&first).unwrap()
}

fn words(object: &serde_json::Value) -> Vec<Vec<String>> {
    let statements = object["create"].as_array().unwrap().iter();
    let texts = statements.map(|sql| sql.as_str().unwrap());
    texts
        .map(|sql| {
            let table = sql.starts_with("CREATE TABLE");
            let mut words: Vec<String> = Vec::new();
            for word in sql.split_whitespace() {
                let start = table && words.ends_with(&["START".to_owned(), "WITH".to_owned()]);
                if !start {
                    words.push(word.trim_end_matches(',').to_owned());
                }
            }
            words.sort();
            words
        })
        .collect()
}

fn alike(object: &serde_json::Value, other: &serde_json::Value) -> bool {
    let without_create = |object: &serde_json::Value| {
        let mut object = object.clone();
        object["create"].take();
        object
    };
    words(object) == words(other) && without_create(object) == without_create(other)
}

fn same_objects(folder: &Path) {
    let objects = |name| head(folder, name)["objects"].as_array().unwrap().clone();
    let (first, second) = (objects("first"), objects("second"));
    let mut different = Vec::new();
    for object in &first {
        let same = second
            .iter()
            .find(|other| other["label"] == object["label"]);
        if !same.is_some_and(|other| alike(object, other)) {
            different.push(format!("{object:#}\nbecame {same:#?}"));
        }
    }
    assert!(different.is_empty(), "{}", different.join("\n"));
    assert_eq!(first.len(), second.len());
}

fn every_type(product: &'static str) {
    let catalog = catalog(product);
    let mut database = open(product);
    database.empty();
    for sql in &catalog.setup {
        database.run(sql);
    }
    let mut reads = Vec::new();
    for (number, column) in catalog.types.iter().enumerate() {
        let null = column.null().unwrap_or_default();
        let declared = &column.declared;
        database.run(&format!(
            "CREATE TABLE t{number} (id INT NOT NULL PRIMARY KEY, v {declared} {null})"
        ));
        let literals = column.values.iter().map(|sample| sample.0.as_str());
        for (id, literal) in (1..).zip(literals.chain(column.null())) {
            database.run(&format!(
                "INSERT INTO t{number} (id, v) VALUES ({id}, {literal})"
            ));
        }
        reads.push((
            declared,
            format!("SELECT id, v FROM t{number} ORDER BY id"),
            format!("t{number}"),
        ));
    }
    let before: Vec<_> = reads.iter().map(|(_, sql, _)| database.read(sql)).collect();
    let output = database.job(BackupDirection::Backup, "first").unwrap();
    let left_out: Vec<&String> = output
        .iter()
        .filter(|line| line.starts_with("Left out: "))
        .collect();
    println!("{product}: {left_out:#?}");
    database.empty();
    database.job(BackupDirection::Restore, "first").unwrap();
    for sql in catalog.setup.iter().filter(|sql| sql.starts_with("SET ")) {
        database.run(sql);
    }
    let mut restored = 0;
    let mut problems = Vec::new();
    for ((declared, sql, table), wanted) in reads.iter().zip(before) {
        let part = format!(" {table} (").to_uppercase();
        let named = |line: &&String| {
            let line = line.replace(": dbo.", ": ").to_uppercase();
            line.contains(&part)
        };
        if left_out.iter().any(named) {
            continue;
        }
        let stored = database.read(sql);
        restored += 1;
        if stored != wanted {
            problems.push(format!("{declared}: {wanted:?} became {stored:?}"));
        }
    }
    println!("{product}: {restored} of {} types restored", reads.len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(restored * 10 >= reads.len() * 8);
    database.empty();
}

fn every_object(product: &'static str, setup: &str, reads: &[&str]) {
    let mut database = open(product);
    database.empty();
    let statements = setup.split("\nGO\n").map(str::trim);
    for sql in statements.filter(|sql| !sql.is_empty()) {
        database.run(sql);
    }
    let before: Vec<_> = reads.iter().map(|sql| database.read(sql)).collect();
    let output = database.job(BackupDirection::Backup, "first").unwrap();
    println!("{output:#?}");
    let names_scope = head(database.folder.path(), "first")["names_scope"] == true;
    assert_eq!(names_scope, product == "clickhouse");
    database.empty();
    database.job(BackupDirection::Restore, "first").unwrap();
    for (sql, wanted) in reads.iter().zip(before) {
        assert_eq!(database.read(sql), wanted, "{sql}");
    }
    database.job(BackupDirection::Backup, "second").unwrap();
    same_objects(database.folder.path());
    let error = database.job(BackupDirection::Restore, "first").unwrap_err();
    assert!(error.ends_with("The database did not change."), "{error}");
    database.empty();
}

#[test]
#[ignore = "requires disposable SQL Server fixture"]
fn sqlserver_backs_up_every_column_type() {
    every_type("sqlserver");
}

#[test]
#[ignore = "requires disposable Oracle fixture"]
fn oracle_backs_up_every_column_type() {
    every_type("oracle");
}

#[test]
#[ignore = "requires disposable ClickHouse server"]
fn clickhouse_backs_up_every_column_type() {
    every_type("clickhouse");
}

#[test]
#[ignore = "requires disposable SQL Server fixture"]
fn sqlserver_backs_up_every_object() {
    every_object(
        "sqlserver",
        include_str!("objects/sqlserver.sql"),
        &[
            "SELECT id, code, name FROM sales.customers ORDER BY id",
            "SELECT id, customer, price, tax FROM sales.orders ORDER BY id",
            "SELECT customer, total FROM sales.all_totals ORDER BY customer",
            "SELECT customer, number FROM sales.kept ORDER BY customer",
            "SELECT IDENT_CURRENT('sales.customers'), IDENT_INCR('sales.customers')",
            "SELECT name, is_disabled FROM sys.triggers ORDER BY name",
            "SELECT name, is_disabled, is_not_trusted FROM sys.foreign_keys ORDER BY name",
            "SELECT CONVERT(varchar(40), moment, 121) FROM sales.moments ORDER BY 1",
        ],
    );
}

#[test]
#[ignore = "requires disposable Oracle fixture"]
fn oracle_backs_up_every_object() {
    every_object(
        "oracle",
        include_str!("objects/oracle.sql"),
        &[
            "SELECT id, name, loud FROM customers ORDER BY id",
            "SELECT id, customer, price, tax FROM orders ORDER BY id",
            "SELECT customer, total FROM all_totals ORDER BY customer",
            "SELECT customer, total FROM kept ORDER BY customer",
            "SELECT TO_CHAR(moment, 'YYYY-MM-DD HH24:MI:SS.FF9 TZR TZD') FROM moments ORDER BY id",
            "SELECT x.page.getStringVal() FROM pages x ORDER BY id",
            "SELECT shop.price_of(1) FROM dual",
            "SELECT trigger_name, status FROM user_triggers ORDER BY 1",
            "SELECT constraint_name, status, validated FROM user_constraints WHERE constraint_name NOT LIKE 'SYS%' ORDER BY 1",
            "SELECT object_name, object_type, status FROM user_objects WHERE generated = 'N' AND object_type <> 'LOB' ORDER BY 1, 2",
            "SELECT comments FROM user_col_comments WHERE comments IS NOT NULL",
        ],
    );
}

#[test]
#[ignore = "requires disposable ClickHouse server"]
fn clickhouse_backs_up_every_object() {
    every_object(
        "clickhouse",
        include_str!("objects/clickhouse.sql"),
        &[
            "SELECT id, name, made FROM people ORDER BY id",
            "SELECT id, version FROM versions ORDER BY id, version",
            "SELECT id, sumMerge(total) FROM totals GROUP BY id ORDER BY id",
            "SELECT id, sign FROM signs ORDER BY id, sign",
            "SELECT id, total FROM all_people ORDER BY id",
            "SELECT id FROM target ORDER BY id",
            "SELECT id FROM notes ORDER BY id",
            "SELECT name, engine FROM system.tables WHERE database = currentDatabase() ORDER BY name",
        ],
    );
}
