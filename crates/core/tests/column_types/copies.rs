use crate::catalog::{Catalog, ColumnType, catalog};
use crate::servers::{self, Fixture};
use crate::{Check, SOURCE, shown};
use choscordb_core::{Engine, EngineConfig, Event, MigrationRequest, TableExportObject};
use choscordb_driver_api::{
    ConnectionId, ConnectionOptions, DriverError, ErrorKind, GridEditDriver, QueryOptions, Row,
    Value,
};
use choscordb_export::sql_identifier;
use std::time::{Duration, Instant};

const COPY_DATABASE: &str = "column_type_copies";
const WAIT: Duration = Duration::from_secs(20);

struct Side {
    product: &'static str,
    fixture: Fixture,
}

struct Pair {
    engine: Engine,
    exact: bool,
    empty_is_null: bool,
    copy: String,
    copy_rows: String,
    source: ConnectionId,
    target: ConnectionId,
}

pub fn wait(engine: &mut Engine, wanted: impl Fn(&Event) -> bool) -> Check<Event> {
    wait_within(engine, WAIT, wanted)
}

pub fn wait_within(
    engine: &mut Engine,
    limit: Duration,
    wanted: impl Fn(&Event) -> bool,
) -> Check<Event> {
    let started = Instant::now();
    while started.elapsed() < limit {
        match engine.try_event() {
            Some(event) if wanted(&event) => return Ok(event),
            Some(Event::ConnectionFailed { error, .. } | Event::QueryFailed { error, .. }) => {
                return Err(error.message);
            }
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    Err("no event arrived in time".into())
}

pub fn rows(engine: &mut Engine, connection: ConnectionId, sql: &str) -> Check<Vec<Row>> {
    let options = QueryOptions {
        auto_commit: true,
        ..Default::default()
    };
    let failed = |message: String| -> String { format!("{sql}: {message}") };
    let query = engine
        .execute(connection, sql.into(), options)
        .map_err(|error| failed(error.to_string()))?;
    wait(
        engine,
        |event| matches!(event, Event::Schema { query: done, .. } if *done == query),
    )
    .map_err(failed)?;
    engine
        .fetch_page(query)
        .map_err(|error| failed(error.to_string()))?;
    let page = wait(
        engine,
        |event| matches!(event, Event::Page { query: done, .. } if *done == query),
    )
    .map_err(failed)?;
    let Event::Page { page, .. } = page else {
        return Err(failed("no page".into()));
    };
    let rows = page.rows.clone();
    engine
        .release_query(query)
        .map_err(|error| error.to_string())?;
    Ok(rows)
}

pub fn run(engine: &mut Engine, connection: ConnectionId, sql: &str) -> Check {
    engine
        .apply_ddl(connection, vec![sql.into()], 7)
        .map_err(|error| error.to_string())?;
    match wait(engine, |event| {
        matches!(event, Event::EditApplied { .. } | Event::EditFailed { .. })
    })? {
        Event::EditFailed { error, .. } => Err(format!("{sql}: {}", error.message)),
        _ => Ok(()),
    }
}

fn copied_names(source: &Fixture, target: &Fixture) -> (String, String) {
    let dialect = GridEditDriver::from_id(target.driver.id()).unwrap().into();
    let folded = source.driver.id() == "oracle";
    let name = |name: &str| {
        let name = if folded {
            name.to_uppercase()
        } else {
            name.to_owned()
        };
        sql_identifier(&name, dialect).unwrap()
    };
    let (table, id, value) = (name(SOURCE), name("id"), name("v"));
    let select = format!("SELECT {id}, {value} FROM {table} ORDER BY {id}");
    (table, select)
}

fn connect(source: Side, target: Side) -> Pair {
    let (copy, copy_rows) = copied_names(&source.fixture, &target.fixture);
    let exact = source.product == target.product;
    let empty_is_null = target.product == "oracle";
    let mut drivers = vec![source.fixture.driver.clone()];
    if source.fixture.driver.id() != target.fixture.driver.id() {
        drivers.push(target.fixture.driver.clone());
    }
    let mut engine = Engine::new(EngineConfig::default(), drivers).unwrap();
    let mut open = |side: Side| {
        let connection = engine
            .connect(side.fixture.driver.id(), side.fixture.options)
            .unwrap();
        wait(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        })
        .unwrap_or_else(|message| panic!("{}: {message}", side.product));
        connection
    };
    let (source, target) = (open(source), open(target));
    Pair {
        engine,
        exact,
        empty_is_null,
        copy,
        copy_rows,
        source,
        target,
    }
}

fn prepare(pair: &mut Pair, column: &ColumnType) -> Check {
    run(
        &mut pair.engine,
        pair.source,
        &format!("DROP TABLE IF EXISTS {SOURCE}"),
    )?;
    let null = column.null().unwrap_or_default();
    let create = format!(
        "CREATE TABLE {SOURCE} (id INT NOT NULL PRIMARY KEY, v {} {null})",
        column.declared
    );
    run(&mut pair.engine, pair.source, &create)?;
    let literals = column.values.iter().map(|sample| sample.0.as_str());
    for (id, literal) in (1..).zip(literals.chain(column.null())) {
        let sql = format!("INSERT INTO {SOURCE} (id, v) VALUES ({id}, {literal})");
        run(&mut pair.engine, pair.source, &sql)?;
    }
    Ok(())
}

fn copy(pair: &mut Pair, catalog: &Catalog) -> Check<Result<Vec<String>, DriverError>> {
    let sql = catalog.table_id.replace("{table}", SOURCE);
    let found = rows(&mut pair.engine, pair.source, &sql)?;
    let object = TableExportObject {
        object_id: shown(&found[0][0]).1,
        qualified_name: match catalog.driver.as_str() {
            "oracle" => SOURCE.to_uppercase(),
            _ => SOURCE.into(),
        },
        kind: "table".into(),
        relation_subtype: String::new(),
    };
    let request = MigrationRequest {
        tables: vec![object],
    };
    let run = pair
        .engine
        .start_migration(pair.source, pair.target, request)
        .map_err(|error| error.to_string())?;
    let ended = wait(
        &mut pair.engine,
        |event| matches!(event, Event::MigrationFinished { run: done, .. } | Event::MigrationFailed { run: done, .. } if *done == run),
    )?;
    Ok(match ended {
        Event::MigrationFinished { notes, .. } => Ok(notes),
        Event::MigrationFailed { error, .. } => Err(error),
        _ => return Err("the copy did not end".into()),
    })
}

fn plain(text: &str) -> String {
    let text = text.strip_suffix("+00:00").unwrap_or(text).trim_end();
    let text = match text.as_bytes().get(10) {
        Some(b'T') => text.replacen('T', " ", 1),
        _ => text.to_owned(),
    };
    let fraction = text
        .rfind('.')
        .is_some_and(|dot| text[dot + 1..].bytes().all(|byte| byte.is_ascii_digit()));
    if fraction {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

fn minutes_since_1970(text: &str) -> Option<(i64, &str)> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let clock = number(11..13)? * 60 + number(14..16)?;
    let rest = 16 + text.get(16..)?.rfind(['+', '-'])?;
    let sign = if text[rest..].starts_with('-') { -1 } else { 1 };
    let offset = sign * (number(rest + 1..rest + 3)? * 60 + number(rest + 4..rest + 6)?);
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let leap_days = shifted_year / 4 - shifted_year / 100 + shifted_year / 400;
    let days = shifted_year * 365 + leap_days + day_of_year - 719_468;
    Some((
        days * 1_440 + clock - offset,
        text[16..rest]
            .trim_end()
            .trim_end_matches('0')
            .trim_end_matches('.'),
    ))
}

fn same_moment(wanted: &str, copied: &str) -> bool {
    let moment = minutes_since_1970(wanted);
    moment.is_some() && moment == minutes_since_1970(copied)
}

#[test]
fn a_moment_is_the_same_in_each_offset() {
    let moment = "2024-02-29 02:34:56.1000000 +05:30";
    assert!(same_moment(moment, "2024-02-28 21:04:56.1+00:00"));
    assert!(!same_moment(moment, "2024-02-28 21:04:56.2+00:00"));
    assert!(!same_moment(moment, "2024-02-29 02:34:56.1+00:00"));
    assert!(!same_moment(moment, "2024-02-28 21:04:56.1"));
}

fn same_value(exact: bool, source: &Row, target: &Row) -> bool {
    let (kind, wanted) = shown(&source[1]);
    let (copied_kind, copied) = shown(&target[1]);
    if exact || (kind == "null") != (copied_kind == "null") {
        return (kind, wanted) == (copied_kind, copied);
    }
    if copied_kind == "json" {
        let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).ok();
        return json(&wanted).is_some() && json(&wanted) == json(&copied);
    }
    if let (Value::Binary(bytes), Value::Text(text)) | (Value::Text(text), Value::Binary(bytes)) =
        (&source[1], &target[1])
    {
        return bytes == text.as_bytes();
    }
    let number = |text: &str| text.parse::<f64>().ok();
    let same_number = kind == "real" && number(&wanted) == number(&copied);
    let truth = |text: &str| matches!(text, "1" | "true");
    let boolean = kind == "boolean" || copied_kind == "boolean";
    let same_bool = boolean && truth(&wanted) == truth(&copied);
    same_number || same_bool || same_moment(&wanted, &copied) || plain(&wanted) == plain(&copied)
}

fn copied(pair: &mut Pair, exact: bool, source_value: &str) -> Check {
    let sql = format!("SELECT id, {source_value} FROM {SOURCE} ORDER BY id");
    let wanted = rows(&mut pair.engine, pair.source, &sql)?;
    let select = pair.copy_rows.clone();
    let stored = rows(&mut pair.engine, pair.target, &select)?;
    let empty_is_null = pair.empty_is_null;
    let emptied = |row: &Row, copy: &Row| {
        empty_is_null && shown(&row[1]).1.is_empty() && shown(&copy[1]).0 == "null"
    };
    let different: Vec<String> = wanted
        .iter()
        .enumerate()
        .filter(|(index, row)| {
            !stored
                .get(*index)
                .is_some_and(|copy| same_value(exact, row, copy) || emptied(row, copy))
        })
        .map(|(index, row)| {
            format!(
                "{:?} became {:?}",
                shown(&row[1]),
                stored.get(index).map(|row| shown(&row[1]))
            )
        })
        .collect();
    if different.is_empty() && stored.len() == wanted.len() {
        Ok(())
    } else {
        Err(different.join("; "))
    }
}

fn copy_type(pair: &mut Pair, catalog: &Catalog, column: &ColumnType) -> Check<Option<String>> {
    prepare(pair, column)?;
    let ended = copy(pair, catalog)?;
    if let Err(error) = &ended {
        let unchanged = "The target database did not change.";
        if !error.message.ends_with(unchanged) || error.kind != ErrorKind::InvalidInput {
            return Err(format!("{:?}: {}", error.kind, error.message));
        }
        let select = pair.copy_rows.clone();
        return match rows(&mut pair.engine, pair.target, &select) {
            Ok(_) => Err(format!("a refused copy left its table: {}", error.message)),
            Err(_) => Ok(Some(error.message.clone())),
        };
    }
    let same_type =
        ended.is_ok_and(|notes| notes.is_empty()) && !column.declared.eq_ignore_ascii_case("json");
    let local_time =
        !pair.exact && catalog.driver == "clickhouse" && column.declared.starts_with("DateTime(");
    let source_value = if local_time {
        "toTimeZone(v, 'UTC')"
    } else {
        "v"
    };
    let outcome = copied(pair, pair.exact && same_type, source_value);
    let drop = format!("DROP TABLE {}", pair.copy);
    run(&mut pair.engine, pair.target, &drop)?;
    outcome.map(|()| None)
}

fn copy_every_type(source: Side, target: Side) {
    let names = format!("{} to {}", source.product, target.product);
    let catalog = catalog(source.product);
    let mut pair = connect(source, target);
    for sql in &catalog.setup {
        run(&mut pair.engine, pair.source, sql).unwrap();
    }
    let only = std::env::var("CHOSCORDB_TEST_COLUMN_TYPE").ok();
    let mut problems = Vec::new();
    let mut copied = 0;
    for column in &catalog.types {
        if only.as_ref().is_some_and(|only| *only != column.declared) {
            continue;
        }
        match copy_type(&mut pair, &catalog, column) {
            Ok(None) => copied += 1,
            Ok(Some(refusal)) => println!("{names}: {}: refused: {refusal}", column.declared),
            Err(problem) => {
                problems.push(format!("{}: {problem}", column.declared));
                let leftover = format!("DROP TABLE {}", pair.copy);
                if let Err(absent) = run(&mut pair.engine, pair.target, &leftover) {
                    println!("{names}: nothing to clean: {absent}");
                }
            }
        }
    }
    println!("{names}: {copied} of {} types copied", catalog.types.len());
    assert!(problems.is_empty(), "{names}:\n{}", problems.join("\n"));
    assert!(copied > 0, "{names} copied nothing");
}

#[test]
#[ignore = "requires disposable Oracle fixture"]
fn oracle_copies_empty_large_values() {
    let folder = tempfile::tempdir().unwrap();
    for (target, lengths, wanted) in [
        ("oracle", "NVL(DBMS_LOB.GETLENGTH(\"C\"), -1)", ["0", "-1"]),
        ("sqlite", "coalesce(length(\"C\"), -1)", ["0", "-1"]),
    ] {
        for large in ["CLOB", "BLOB"] {
            let source = side("oracle", folder.path(), false);
            let mut pair = connect(source, side(target, folder.path(), true));
            let drop = format!("DROP TABLE IF EXISTS {SOURCE}");
            let create = format!("CREATE TABLE {SOURCE} (id INT PRIMARY KEY, c {large})");
            let fill = format!("INSERT INTO {SOURCE} VALUES (1, EMPTY_{large}()), (2, NULL)");
            for sql in [drop, create, fill] {
                run(&mut pair.engine, pair.source, &sql).unwrap();
            }
            copy(&mut pair, &catalog("oracle")).unwrap().unwrap();
            let select = format!("SELECT {lengths} FROM {} ORDER BY \"ID\"", pair.copy);
            let stored = rows(&mut pair.engine, pair.target, &select).unwrap();
            let stored: Vec<String> = stored.iter().map(|row| shown(&row[0]).1).collect();
            assert_eq!(stored, wanted, "{large} to {target}");
            let drop = format!("DROP TABLE {}", pair.copy);
            run(&mut pair.engine, pair.target, &drop).unwrap();
        }
    }
}

fn file(product: &'static str, folder: &std::path::Path, name: &str) -> Side {
    let path = folder.join(name);
    let mut fixture = match product {
        "duckdb" => servers::duckdb(),
        _ => servers::sqlite(),
    };
    fixture.options = match fixture.options {
        ConnectionOptions::Duckdb { read_only, .. } => {
            ConnectionOptions::Duckdb { path, read_only }
        }
        _ => ConnectionOptions::Sqlite {
            path,
            read_only: false,
        },
    };
    Side { product, fixture }
}

fn server(product: &'static str) -> Fixture {
    match product {
        "postgres" => servers::postgres("CHOSCORDB_TEST_POSTGRES"),
        "mysql" => servers::mysql(),
        "mariadb" => servers::mariadb(),
        "sqlserver" => servers::sqlserver(),
        "oracle" => servers::oracle("CHOSCORDB_TEST_ORACLE"),
        _ => servers::clickhouse(),
    }
}

fn copy_database(product: &'static str) -> Fixture {
    if product == "oracle" {
        return servers::oracle("CHOSCORDB_TEST_ORACLE_COPIES");
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut server = servers::open(server(product)).await;
        for sql in ["DROP DATABASE IF EXISTS", "CREATE DATABASE"] {
            let sql = format!("{sql} {COPY_DATABASE}");
            crate::query(&mut *server.connection, &sql).await.unwrap();
        }
        server.connection.close().await.unwrap();
    });
    let mut fixture = server(product);
    match &mut fixture.options {
        ConnectionOptions::Postgres { database, .. }
        | ConnectionOptions::Mysql { database, .. }
        | ConnectionOptions::Mariadb { database, .. }
        | ConnectionOptions::SqlServer { database, .. }
        | ConnectionOptions::ClickHouse { database, .. } => *database = COPY_DATABASE.into(),
        _ => panic!("{product} has no second database"),
    }
    fixture
}

pub fn backup_database(product: &'static str) -> Fixture {
    copy_database(product)
}

fn side(product: &'static str, folder: &std::path::Path, target: bool) -> Side {
    match (product, target) {
        ("sqlite" | "duckdb", true) => file(product, folder, "target.db"),
        ("sqlite" | "duckdb", false) => file(product, folder, "source.db"),
        (_, true) => Side {
            product,
            fixture: copy_database(product),
        },
        (_, false) => Side {
            product,
            fixture: server(product),
        },
    }
}

fn copies(pairs: &[(&'static str, &'static str)]) {
    for (source, target) in pairs {
        let folder = tempfile::tempdir().unwrap();
        let source = side(source, folder.path(), false);
        copy_every_type(source, side(target, folder.path(), true));
    }
}

fn copies_with_sqlite(product: &'static str) {
    copies(&[(product, product), (product, "sqlite"), ("sqlite", product)]);
}

#[test]
fn sqlite_copies_every_column_type() {
    copies(&[("sqlite", "sqlite")]);
}

#[test]
#[ignore = "requires disposable PostgreSQL fixture"]
fn postgres_copies_every_column_type() {
    copies_with_sqlite("postgres");
}

#[test]
#[ignore = "requires disposable MySQL fixture"]
fn mysql_copies_every_column_type() {
    copies_with_sqlite("mysql");
}

#[test]
#[ignore = "requires disposable MariaDB fixture"]
fn mariadb_copies_every_column_type() {
    copies_with_sqlite("mariadb");
}

#[test]
#[ignore = "requires disposable SQL Server fixture"]
fn sqlserver_copies_every_column_type() {
    copies_with_sqlite("sqlserver");
}

#[test]
#[ignore = "requires disposable Oracle fixture"]
fn oracle_copies_every_column_type() {
    copies_with_sqlite("oracle");
}

#[test]
#[ignore = "requires the DuckDB engine"]
fn duckdb_copies_every_column_type() {
    copies_with_sqlite("duckdb");
}

#[test]
#[ignore = "requires disposable ClickHouse server"]
fn clickhouse_copies_every_column_type() {
    copies_with_sqlite("clickhouse");
}

#[test]
#[ignore = "requires the servers that CHOSCORDB_TEST_COPY names, such as postgres:mysql"]
fn a_named_pair_copies_every_column_type() {
    let pair = std::env::var("CHOSCORDB_TEST_COPY").expect("CHOSCORDB_TEST_COPY names a pair");
    let (source, target) = pair.split_once(':').expect("source:target");
    let known = |name: &str| {
        [
            "sqlite",
            "duckdb",
            "postgres",
            "mysql",
            "mariadb",
            "sqlserver",
            "oracle",
            "clickhouse",
        ]
        .into_iter()
        .find(|product| *product == name)
        .expect("a known product")
    };
    copies(&[(known(source), known(target))]);
}
