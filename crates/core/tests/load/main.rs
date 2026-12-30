mod harness;

use choscordb_core::*;
use choscordb_driver_api::*;
use choscordb_sql_language as sql_language;
use harness::*;
use std::{io::Write, path::PathBuf, time::Instant};

#[test]
fn browse_keeps_memory_flat() {
    let rows = Level::current().pick(60_000, 200_000, 2_000_000);
    let measure = Measure::start("browse");
    let mut load = Load::new();
    let connection = load.sqlite(":memory:".as_ref());
    let query = load.execute(connection, wide_rows(rows));
    assert_eq!(load.browse(query), rows);
    assert_eq!(load.stored_page(query, 0), (0, 1_000));
    load.close();
    let usage = measure.finish(rows);
    assert_peak(usage, 90 * MIB);
    assert_allocated_per_unit(usage, rows, 4_000);
}

#[test]
fn sort_and_filter_keep_memory_flat() {
    let rows = Level::current().pick(20_000, 50_000, 500_000);
    let measure = Measure::start("sort_filter");
    let mut load = Load::new();
    let connection = load.sqlite(":memory:".as_ref());
    let query = load.execute(connection, wide_rows(rows));
    load.page(query);
    let sort = |column, direction| ResultSort { column, direction };
    for (filters, sorts, expected) in [
        (vec![], vec![sort(1, SortDirection::Descending)], rows),
        (
            vec![FilterCondition {
                column: 0,
                operator: FilterOperator::LessThanOrEqual,
                value: Some(Value::Integer(rows as i64 / 2)),
            }],
            vec![
                sort(3, SortDirection::Ascending),
                sort(2, SortDirection::Descending),
            ],
            rows / 2,
        ),
    ] {
        load.engine
            .apply_result_view(query, filters, sorts)
            .unwrap();
        let applied = load.next(|event| match event {
            Event::ResultViewApplied { query: id, rows } if id == query => Some(rows),
            _ => None,
        });
        assert_eq!(applied as usize, expected);
        assert_eq!(load.stored_page(query, 0).0, 0);
    }
    load.close();
    let usage = measure.finish(rows);
    assert_peak(usage, 90 * MIB);
    assert_allocated_per_unit(usage, rows, 40_000);
}

#[test]
fn exports_keep_memory_flat() {
    let rows = Level::current().pick(20_000, 50_000, 500_000);
    let measure = Measure::start("export");
    let mut load = Load::new();
    let connection = load.sqlite(":memory:".as_ref());
    let (directory, _) = scratch();
    for (name, format) in [
        ("rows.csv", ExportFormat::Csv(CsvOptions::default())),
        ("rows.json", ExportFormat::Json),
        ("rows.xlsx", ExportFormat::Xlsx),
        (
            "rows.sql",
            ExportFormat::SqlInsert {
                table: vec!["rows".into()],
                dialect: SqlDialect::Sqlite,
            },
        ),
    ] {
        let query = load.execute(connection, wide_rows(rows));
        load.page(query);
        let path = directory.path().join(name);
        let export = load
            .engine
            .start_export(query, path.clone(), format)
            .unwrap();
        let written = load.next(|event| match event {
            Event::ExportFinished {
                export: id, rows, ..
            } if id == export => Some(rows),
            _ => None,
        });
        assert_eq!(written as usize, rows);
        assert!(std::fs::metadata(&path).unwrap().len() > 0);
        load.engine.release_query(query).unwrap();
    }
    load.close();
    let usage = measure.finish(rows);
    assert_peak(usage, 90 * MIB);
    assert_allocated_per_unit(usage, rows, 20_000);
}

#[test]
fn imports_and_sql_files_keep_memory_flat() {
    let rows = Level::current().pick(10_000, 30_000, 100_000);
    let measure = Measure::start("import");
    let mut load = Load::new();
    let (directory, database) = scratch();
    let connection = load.sqlite(&database);
    let csv = directory.path().join("rows.csv");
    let script = directory.path().join("rows.sql");
    {
        let mut csv = std::io::BufWriter::new(std::fs::File::create(&csv).unwrap());
        let mut script = std::io::BufWriter::new(std::fs::File::create(&script).unwrap());
        writeln!(csv, "id,name,amount").unwrap();
        writeln!(script, "CREATE TABLE scripted(id INTEGER, name TEXT);").unwrap();
        for row in 0..rows {
            writeln!(csv, "{row},\"customer, number {row:060}\",{row}.25").unwrap();
            writeln!(
                script,
                "INSERT INTO scripted VALUES ({row}, 'name {row:060}');"
            )
            .unwrap();
        }
    }
    let import = load
        .engine
        .import_table(
            connection,
            TableImportRequest {
                driver: GridEditDriver::Sqlite,
                file: ImportFile {
                    path: csv,
                    format: ImportFileFormat::Csv(CsvReadOptions::default()),
                    encoding: ImportEncoding::Utf8,
                },
                target: TableImportTarget::New {
                    qualified_name: "\"main\".\"imported\"".into(),
                },
                mapping: ["id", "name", "amount"]
                    .into_iter()
                    .enumerate()
                    .map(|(source, target)| ImportMapping {
                        target: target.into(),
                        source,
                    })
                    .collect(),
                conflict: ImportConflict::Stop,
            },
        )
        .unwrap();
    let imported = load.next(|event| match event {
        Event::TableImportFinished { import: id, rows } if id == import => Some(rows),
        _ => None,
    });
    assert_eq!(imported as usize, rows);
    let run = load
        .engine
        .run_sql_file(
            connection,
            SqlFileRun {
                file: script,
                dialect: sql_language::SqlDialect::Standard,
                mode: SqlFileMode::Transaction,
            },
        )
        .unwrap();
    let ran = load.next(|event| match event {
        Event::SqlFileFinished {
            run: id,
            statements,
            failed: 0,
            ..
        } if id == run => Some(statements),
        _ => None,
    });
    assert_eq!(ran as usize, rows + 1);
    load.close();
    let usage = measure.finish(rows);
    assert_peak(usage, 40 * MIB);
    assert_allocated_per_unit(usage, rows, 20_000);
}

#[test]
fn many_connections_share_one_memory_budget() {
    let rows = Level::current().pick(3_000, 10_000, 100_000);
    let connections = EngineConfig::default().max_connections;
    let measure = Measure::start("connections");
    let mut load = Load::new();
    let ids: Vec<_> = (0..connections)
        .map(|_| load.sqlite(":memory:".as_ref()))
        .collect();
    let mut remaining = std::collections::HashMap::new();
    for id in ids {
        let query = load.execute(id, wide_rows(rows));
        load.engine.fetch_page(query).unwrap();
        remaining.insert(query, rows);
    }
    while !remaining.is_empty() {
        let (query, count, more) = load.next(|event| match event {
            Event::Page { query, page, .. } => Some((query, page.rows.len(), page.has_more)),
            _ => None,
        });
        let left = remaining.get_mut(&query).unwrap();
        *left -= count;
        if more {
            load.engine.fetch_page(query).unwrap();
        } else {
            assert_eq!(remaining.remove(&query), Some(0));
        }
    }
    let budget = PageMemoryConfig::default().global_bytes;
    assert!(load.engine.memory_usage().peak_bytes <= budget);
    load.close();
    let usage = measure.finish(rows * connections);
    assert_peak(usage, budget);
    assert_allocated_per_unit(usage, rows * connections, 5_000);
}

#[test]
fn many_open_results_stay_inside_the_memory_budget() {
    let results = Level::current().pick(60, 200, EngineConfig::default().max_queries);
    let measure = Measure::start("open_results");
    let mut load = Load::new();
    let connection = load.sqlite(":memory:".as_ref());
    let queries: Vec<_> = (0..results)
        .map(|_| {
            let query = load.execute(connection, wide_rows(2_000));
            assert_eq!(load.browse(query), 2_000);
            query
        })
        .collect();
    for query in &queries {
        assert_eq!(load.stored_page(*query, 1), (1_000, 1_000));
    }
    for query in queries {
        load.engine.release_query(query).unwrap();
    }
    load.close();
    let usage = measure.finish(results);
    assert_peak(usage, PageMemoryConfig::default().global_bytes);
}

#[test]
fn cancel_ends_a_long_query_inside_the_grace_period() {
    let cancels = Level::current().pick(5, 20, 200);
    let measure = Measure::start("cancel");
    let mut load = Load::new();
    let connection = load.sqlite(":memory:".as_ref());
    let grace = EngineConfig::default().cancellation_grace;
    for _ in 0..cancels {
        let asked = Instant::now();
        cancel_running(&mut load, connection, ENDLESS.into());
        assert!(
            asked.elapsed() < grace,
            "the cancel waited for the grace period"
        );
    }
    load.close();
    assert_peak(measure.finish(cancels), 16 * MIB);
}

const ENDLESS: &str =
    "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n) SELECT count(*) FROM n";

fn browse_and_sort(load: &mut Load, connection: ConnectionId, sql: String, rows: usize) {
    let query = load.execute(connection, sql);
    assert_eq!(load.browse(query), rows);
    load.engine
        .apply_result_view(
            query,
            vec![],
            vec![ResultSort {
                column: 0,
                direction: SortDirection::Descending,
            }],
        )
        .unwrap();
    load.next(|event| {
        matches!(event, Event::ResultViewApplied { query: id, .. } if id == query).then_some(())
    });
    load.engine.release_query(query).unwrap();
}

fn cancel_running(load: &mut Load, connection: ConnectionId, sql: String) {
    let query = load.execute(connection, sql);
    load.next(|event| {
        matches!(event, Event::QueryState { query: id, state: QueryState::Running } if id == query)
            .then_some(())
    });
    load.engine.cancel(query).unwrap();
    load.next(|event| {
        matches!(event, Event::QueryFailed { query: id, .. } if id == query).then_some(())
    });
    load.engine.release_query(query).unwrap();
}

fn settled_heap(load: &mut Load, connection: ConnectionId) -> usize {
    let last = load.execute(connection, "SELECT 1".into());
    assert_eq!(load.browse(last), 1);
    load.engine.release_query(last).unwrap();
    let idle = load.execute(connection, "SELECT 1 WHERE 1 = 0".into());
    assert_eq!(load.browse(idle), 0);
    assert!(load.engine.cache_usage().resident_bytes < 1_024);
    live_heap()
}

#[test]
fn a_long_session_does_not_leak() {
    let cycles = Level::current().pick(60, 200, 5_000);
    let measure = Measure::start("long_session");
    let mut load = Load::new();
    let keeper = load.sqlite(":memory:".as_ref());
    let cycle = |load: &mut Load| {
        let connection = load.sqlite(":memory:".as_ref());
        for owner in [keeper, connection] {
            browse_and_sort(load, owner, wide_rows(1_500), 1_500);
        }
        load.disconnect(connection);
    };
    for _ in 0..cycles / 3 {
        cycle(&mut load);
    }
    let before = settled_heap(&mut load, keeper);
    for _ in 0..cycles {
        cycle(&mut load);
    }
    let growth = settled_heap(&mut load, keeper).saturating_sub(before);
    assert!(
        growth <= 128 * 1024,
        "{growth} bytes stayed after {cycles} sessions"
    );
    load.close();
    assert_peak(measure.finish(cycles), 90 * MIB);
}

#[test]
fn a_large_catalog_loads_in_pages() {
    let tables = Level::current().pick(1_000, 2_500, 10_000);
    let measure = Measure::start("catalog");
    let mut load = Load::new();
    let (_directory, database) = scratch();
    let connection = load.sqlite(&database);
    let sql: String = (0..tables)
        .map(|table| format!("CREATE TABLE table_{table:06}(id INTEGER PRIMARY KEY, name TEXT);\n"))
        .collect();
    let script = database.with_extension("sql");
    std::fs::write(&script, sql).unwrap();
    let run = load
        .engine
        .run_sql_file(
            connection,
            SqlFileRun {
                file: script,
                dialect: sql_language::SqlDialect::Standard,
                mode: SqlFileMode::Transaction,
            },
        )
        .unwrap();
    load.next(|event| {
        matches!(event, Event::SqlFileFinished { run: id, .. } if id == run).then_some(())
    });
    let mut parent = None;
    let mut found = 0;
    loop {
        let mut offset = 0;
        let mut first = None;
        loop {
            load.engine
                .load_metadata_page(connection, parent.clone(), 1, offset, METADATA_PAGE_SIZE)
                .unwrap();
            let (objects, next) = load.next(|event| match event {
                Event::Metadata {
                    objects,
                    next_offset,
                    ..
                } => Some((objects, next_offset)),
                _ => None,
            });
            found += objects
                .iter()
                .filter(|object| object.name.starts_with("table_"))
                .count();
            first = first.or_else(|| objects.first().map(|object| object.id.clone()));
            match next {
                Some(next) => offset = next,
                None => break,
            }
        }
        if found > 0 {
            break;
        }
        parent = Some(first.expect("the catalog has no tables"));
    }
    assert_eq!(found, tables);
    load.close();
    let usage = measure.finish(tables);
    assert_peak(usage, 40 * MIB);
}

#[test]
fn sql_text_work_grows_in_line_with_the_document() {
    let statements = Level::current().pick(500, 2_000, 8_000);
    let document = |statements: usize| -> String {
        (0..statements)
            .map(|row| {
                format!(
                    "select a.id, b.name, 'text {row}' from orders a join customers b \
                     on a.customer_id = b.id where a.amount > {row} order by a.id;\n"
                )
            })
            .collect()
    };
    let work = |sql: &str| {
        let dialect = sql_language::SqlDialect::Standard;
        assert!(!sql_language::highlight(sql, sql_language::SqlDialect::Standard).is_empty());
        sql_language::statement_ranges(sql, dialect).len()
    };
    let half = document(statements / 2);
    let full = document(statements);
    let measure = Measure::start("sql_text");
    assert_eq!(work(&half), statements / 2);
    let first = measure.usage().allocated;
    assert_eq!(work(&full), statements);
    let second = measure.usage().allocated - first;
    let usage = measure.finish(statements);
    assert!(
        second <= first * 5 / 2,
        "a document of twice the size allocated {second} bytes, not about twice {first}"
    );
    assert_peak(usage, full.len() * 40 + MIB);
}

fn postgres() -> ConnectionOptions {
    let value = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
    ConnectionOptions::Postgres {
        proxy: None,
        proxy_secret: None,
        host: value("CHOSCORDB_TEST_POSTGRES_HOST"),
        port: value("CHOSCORDB_TEST_POSTGRES_PORT").parse().unwrap(),
        database: value("CHOSCORDB_TEST_POSTGRES_DATABASE"),
        user: value("CHOSCORDB_TEST_POSTGRES_USER"),
        password: Some(Secret::new(value("CHOSCORDB_TEST_POSTGRES_PASSWORD"))),
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls: TlsMode::VerifyFull,
        root_certificate: Some(PathBuf::from(value(
            "CHOSCORDB_TEST_POSTGRES_ROOT_CERTIFICATE",
        ))),
        tls_identity: None,
        ssh: None,
    }
}

fn postgres_rows(rows: usize) -> String {
    format!(
        "SELECT x AS id, lpad(x::text, 60, '0') AS name, x * 1.25 AS amount, now() AS seen \
         FROM generate_series(1, {rows}) AS x"
    )
}

#[test]
#[ignore = "release load level: scripts/performance/gate.py gives the server"]
fn postgres_connections_browse_large_results_with_flat_memory() {
    let rows = Level::current().pick(5_000, 20_000, 100_000);
    let connections = EngineConfig::default().max_connections;
    let measure = Measure::start("postgres");
    let mut load = Load::new();
    let ids: Vec<_> = (0..connections)
        .map(|_| load.connect("postgres", postgres()))
        .collect();
    for id in ids {
        let query = load.execute(id, postgres_rows(rows));
        assert_eq!(load.browse(query), rows);
        cancel_running(&mut load, id, "SELECT pg_sleep(600)".into());
    }
    load.close();
    let usage = measure.finish(rows * connections);
    assert_peak(usage, PageMemoryConfig::default().global_bytes);
    assert_allocated_per_unit(usage, rows * connections, 5_000);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "release load level: scripts/performance/gate.py gives the server and the duration"]
fn a_session_of_hours_keeps_memory_files_and_threads_flat() {
    let minutes: u64 = std::env::var("CHOSCORDB_LOAD_SOAK_MINUTES")
        .expect("set CHOSCORDB_LOAD_SOAK_MINUTES")
        .parse()
        .unwrap();
    let length = std::time::Duration::from_secs(minutes * 60);
    let measure = Measure::start("soak");
    let mut load = Load::new();
    let sqlite = load.sqlite(":memory:".as_ref());
    let server = load.connect("postgres", postgres());
    let mut cycles = 0;
    let mut warm = None;
    let started = Instant::now();
    loop {
        let short = load.connect("postgres", postgres());
        for owner in [server, short] {
            browse_and_sort(&mut load, owner, postgres_rows(1_500), 1_500);
            cancel_running(&mut load, owner, "SELECT pg_sleep(600)".into());
        }
        browse_and_sort(&mut load, sqlite, wide_rows(1_500), 1_500);
        cancel_running(&mut load, sqlite, ENDLESS.into());
        load.disconnect(short);
        cycles += 1;
        if warm.is_none() && started.elapsed() >= length / 5 {
            warm = Some((settled_heap(&mut load, sqlite), process_usage(), cycles));
        }
        if started.elapsed() >= length {
            break;
        }
    }
    let (heap, before, warm_cycles) = warm.unwrap();
    let growth = settled_heap(&mut load, sqlite).saturating_sub(heap);
    let after = process_usage();
    println!(
        "{warm_cycles} warm cycles {before:?}, {cycles} cycles {after:?}, heap growth {growth}"
    );
    assert!(cycles > warm_cycles);
    assert!(growth <= 256 * 1024, "{growth} bytes of heap stayed");
    assert!(
        after.resident <= before.resident + 32 * MIB,
        "resident memory grew from {before:?} to {after:?}"
    );
    assert!(
        after.files <= before.files + 4,
        "open files grew from {before:?} to {after:?}"
    );
    assert!(
        after.threads <= before.threads + 16,
        "threads grew from {before:?} to {after:?}"
    );
    load.close();
    measure.finish(cycles);
}
