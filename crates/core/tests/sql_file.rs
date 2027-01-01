use choscordb_core::{
    MAX_SQL_FILE_STATEMENT_BYTES, SqlFileMode, SqlFileSplitter, SqlFileStatement,
};
use choscordb_sql_language::SqlDialect;

fn statement(line: u64, sql: &str) -> SqlFileStatement {
    SqlFileStatement {
        line,
        sql: sql.into(),
    }
}

#[test]
fn chunks_split_anywhere_give_whole_statements_with_their_lines() {
    let file =
        "\u{feff}-- dump\nCREATE TABLE t (a text);\nINSERT INTO t VALUES ('é;\n');\nSELECT 1";
    let bytes = file.as_bytes();
    for cut in 1..bytes.len() {
        let mut splitter = SqlFileSplitter::new(SqlDialect::Standard);
        let mut statements = splitter.push(&bytes[..cut], false).unwrap();
        statements.extend(splitter.push(&bytes[cut..], true).unwrap());
        assert_eq!(
            statements,
            [
                statement(2, "CREATE TABLE t (a text)"),
                statement(3, "INSERT INTO t VALUES ('é;\n')"),
                statement(5, "SELECT 1"),
            ],
            "cut at byte {cut}"
        );
    }
}

#[test]
fn mysql_dumps_keep_the_delimiter_across_chunks() {
    let file = "DELIMITER ;;\nCREATE TRIGGER x BEFORE INSERT ON t FOR EACH ROW BEGIN SET NEW.a = 1; END ;;\nDELIMITER ;\nSELECT 2;\n";
    let mut splitter = SqlFileSplitter::new(SqlDialect::mysql());
    let mut statements = splitter.push(&file.as_bytes()[..40], false).unwrap();
    statements.extend(splitter.push(&file.as_bytes()[40..], true).unwrap());
    assert_eq!(
        statements,
        [
            statement(
                2,
                "CREATE TRIGGER x BEFORE INSERT ON t FOR EACH ROW BEGIN SET NEW.a = 1; END"
            ),
            statement(4, "SELECT 2"),
        ]
    );
}

#[test]
fn oracle_scripts_split_at_slash_lines_with_their_lines_at_any_chunk_cut() {
    let file = "CREATE TABLE t (id NUMBER);\nCREATE OR REPLACE PROCEDURE p AS\nBEGIN\n  INSERT INTO t VALUES (1);\nEND;\n/\n/* next */ SELECT q'[;]' FROM dual\n/\nBEGIN NULL; END;";
    let bytes = file.as_bytes();
    for cut in 1..bytes.len() {
        let mut splitter = SqlFileSplitter::new(SqlDialect::Oracle);
        let mut statements = splitter.push(&bytes[..cut], false).unwrap();
        statements.extend(splitter.push(&bytes[cut..], true).unwrap());
        assert_eq!(
            statements,
            [
                statement(1, "CREATE TABLE t (id NUMBER)"),
                statement(
                    2,
                    "CREATE OR REPLACE PROCEDURE p AS\nBEGIN\n  INSERT INTO t VALUES (1);\nEND;"
                ),
                statement(7, "SELECT q'[;]' FROM dual"),
                statement(9, "BEGIN NULL; END;"),
            ],
            "cut at byte {cut}"
        );
    }
}

#[test]
fn bad_text_and_huge_statements_fail_with_a_line() {
    let mut splitter = SqlFileSplitter::new(SqlDialect::Standard);
    let error = splitter
        .push(b"SELECT 1;\nSELECT '\xff';", true)
        .unwrap_err();
    assert_eq!(error.line, 2);
    assert_eq!(error.message, "The file is not UTF-8 text.");
    let mut splitter = SqlFileSplitter::new(SqlDialect::Standard);
    let error = splitter
        .push(&vec![b'x'; MAX_SQL_FILE_STATEMENT_BYTES + 1], false)
        .unwrap_err();
    assert_eq!(error.line, 1);
    assert_eq!(
        error.message,
        format!(
            "A statement is larger than {} MiB.",
            MAX_SQL_FILE_STATEMENT_BYTES >> 20
        )
    );
}

#[test]
fn run_modes_have_codes_and_labels() {
    let codes: Vec<_> = SqlFileMode::ALL.iter().map(|mode| mode.code()).collect();
    assert_eq!(codes, ["stop", "continue", "transaction"]);
    assert_eq!(
        SqlFileMode::from_code("transaction"),
        Some(SqlFileMode::Transaction)
    );
    assert_eq!(SqlFileMode::from_code("x"), None);
    assert!(SqlFileMode::available(SqlDialect::Standard).eq(SqlFileMode::ALL));
    assert!(
        SqlFileMode::available(SqlDialect::ClickHouse)
            .eq([SqlFileMode::StopOnError, SqlFileMode::ContinueOnError])
    );
    assert_eq!(SqlFileMode::StopOnError.label(), "Stop at the first error");
    use choscordb_core::export_machine::{ExportState, present_sql_file};
    assert_eq!(
        present_sql_file(&ExportState::Running, "").message,
        "Running the SQL file…"
    );
}

fn wait(
    engine: &mut choscordb_core::Engine,
    predicate: impl Fn(&choscordb_core::Event) -> bool,
) -> choscordb_core::Event {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(event) = engine.try_event()
            && predicate(&event)
        {
            return event;
        }
        assert!(std::time::Instant::now() < until, "event timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn count(path: &std::path::Path) -> i64 {
    rusqlite::Connection::open(path)
        .unwrap()
        .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn the_engine_runs_a_file_in_each_mode() {
    use choscordb_core::{Engine, Event, SqlFileRun};
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("db.sqlite");
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch("CREATE TABLE t (a INTEGER UNIQUE);")
        .unwrap();
    let file = dir.path().join("load.sql");
    std::fs::write(
        &file,
        "INSERT INTO t VALUES (1);\nINSERT INTO t VALUES (1);\nINSERT INTO t VALUES (2);\n",
    )
    .unwrap();
    let mut engine = Engine::new(
        Default::default(),
        vec![std::sync::Arc::new(choscordb_driver_sqlite::SqliteDriver)],
    )
    .unwrap();
    let connection = engine
        .connect(
            "sqlite",
            choscordb_driver_api::ConnectionOptions::Sqlite {
                path: database.clone(),
                read_only: false,
            },
        )
        .unwrap();
    wait(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    let finished = |event: &Event| {
        matches!(
            event,
            Event::SqlFileFinished { .. } | Event::SqlFileFailed { .. }
        )
    };
    let run_as = |engine: &mut Engine, dialect, mode| {
        engine
            .run_sql_file(
                connection,
                SqlFileRun {
                    file: file.clone(),
                    dialect,
                    mode,
                },
            )
            .unwrap();
        wait(engine, finished)
    };
    let run = |engine: &mut Engine, mode| run_as(engine, SqlDialect::Standard, mode);

    let event = run_as(
        &mut engine,
        SqlDialect::ClickHouse,
        SqlFileMode::Transaction,
    );
    assert!(
        matches!(&event, Event::SqlFileFailed { statements: 0, error, .. }
            if error.kind == choscordb_driver_api::ErrorKind::Unsupported),
        "{event:?}"
    );
    assert_eq!(count(&database), 0);

    let event = run(&mut engine, SqlFileMode::Transaction);
    assert!(
        matches!(&event, Event::SqlFileFailed { statements: 1, error, .. }
            if error.message.starts_with("Line 2: ")
                && error.message.ends_with("The transaction was rolled back.")),
        "{event:?}"
    );
    assert_eq!(count(&database), 0);

    let event = run(&mut engine, SqlFileMode::StopOnError);
    assert!(
        matches!(&event, Event::SqlFileFailed { statements: 1, error, .. }
            if error.message.starts_with("Line 2: ")
                && error.message.ends_with("so remove them from the file.")),
        "{event:?}"
    );
    assert_eq!(count(&database), 1);

    let event = run(&mut engine, SqlFileMode::ContinueOnError);
    let Event::SqlFileFinished {
        statements: 1,
        failed: 2,
        errors,
        ..
    } = event
    else {
        panic!("{event:?}");
    };
    assert!(errors[0].starts_with("Line 1: "), "{errors:?}");
    assert!(errors[1].starts_with("Line 2: "), "{errors:?}");
    assert_eq!(count(&database), 2);

    std::fs::remove_file(&file).unwrap();
    let event = run(&mut engine, SqlFileMode::StopOnError);
    assert!(
        matches!(&event, Event::SqlFileFailed { statements: 0, error, .. }
            if error.message.starts_with("The SQL file cannot be read. ")
                && !error.message.contains("os error")),
        "{event:?}"
    );
}

#[test]
fn a_run_with_a_failed_statement_is_never_reported_as_a_success() {
    use choscordb_core::{sql_file_failure, sql_file_progress, sql_file_result};
    let done = sql_file_result(3, 0);
    assert!(!done.failed);
    assert_eq!(done.message, "Ran 3 statements.");
    let partial = sql_file_result(3, 1);
    assert!(partial.failed);
    assert_eq!(partial.message, "Ran 3 statements. 1 statement failed.");
    let stopped = sql_file_failure(1, "disk full");
    assert!(stopped.failed);
    assert_eq!(stopped.message, "Ran 1 statement. disk full");
    let progress = |read, total| sql_file_progress(2, read, total).message;
    assert_eq!(progress(1, 3), "Ran 2 statements. Read 33% of the file.");
    assert_eq!(progress(0, 0), "Ran 2 statements. Read 100% of the file.");
    assert!(progress(u64::MAX, u64::MAX).contains("100%"));
    assert!(progress(9, 3).contains("100%"));
}
