use async_trait::async_trait;
use choscordb_core::{
    BackupDirection, BackupRequest, Engine, EngineConfig, Event, ExportFormat, ExportId,
    ImportEncoding, ImportFile, ImportFileFormat, ImportMapping, SqlFileMode, SqlFileRun,
    TableExportData, TableExportSource, TableExportTarget, TableImportRequest, TableImportTarget,
};
use choscordb_driver_api::*;
use choscordb_sql_language::SqlDialect;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Notify;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Answer {
    #[default]
    Done,
    Refused,
    LostBefore,
    LostAfter,
}

#[derive(Default)]
struct Server {
    saved: Vec<String>,
    pending: Vec<String>,
    open: bool,
    broken: bool,
    commit: Answer,
    rollback: Answer,
    stuck: bool,
}

#[derive(Clone, Default)]
struct FaultyDriver {
    server: Arc<Mutex<Server>>,
    started: Arc<Notify>,
}
struct Session {
    server: Arc<Mutex<Server>>,
    started: Arc<Notify>,
    stop: Arc<Notify>,
}
struct Cancel(Arc<Notify>);
struct Empty;

fn lost() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "The server closed the connection.")
}
fn refused(what: &str) -> DriverError {
    DriverError::new(ErrorKind::Query, format!("{what} refused"))
}

#[async_trait]
impl CancelHandle for Cancel {
    async fn cancel(&self) -> Result<()> {
        self.0.notify_one();
        Ok(())
    }
}
#[async_trait]
impl DatabaseDriver for FaultyDriver {
    fn id(&self) -> &'static str {
        "faulty"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
        let mut server = self.server.lock().unwrap();
        server.broken = false;
        server.open = false;
        server.pending.clear();
        Ok(Box::new(Session {
            server: self.server.clone(),
            started: self.started.clone(),
            stop: Arc::default(),
        }))
    }
}
impl Server {
    fn lose(&mut self) -> DriverError {
        self.broken = true;
        self.open = false;
        self.pending.clear();
        lost()
    }
    fn run(&mut self, sql: &str) -> Result<()> {
        if self.broken {
            return Err(lost());
        }
        match sql.split_whitespace().next() {
            Some("BEGIN") => self.open = true,
            Some("BAD") => return Err(refused("statement")),
            Some("DROP") => return Err(self.lose()),
            _ if self.open => self.pending.push(sql.into()),
            _ => self.saved.push(sql.into()),
        }
        Ok(())
    }
    fn end(&mut self, commit: bool) -> Result<()> {
        if self.broken {
            return Err(lost());
        }
        let answer = if commit { self.commit } else { self.rollback };
        match answer {
            Answer::Refused => return Err(refused(if commit { "commit" } else { "rollback" })),
            Answer::LostBefore => return Err(self.lose()),
            Answer::Done | Answer::LostAfter => {}
        }
        self.open = false;
        let pending = std::mem::take(&mut self.pending);
        if commit {
            self.saved.extend(pending);
        }
        if answer == Answer::LostAfter {
            return Err(self.lose());
        }
        Ok(())
    }
}
impl Session {
    async fn work_until_stopped(&self, stuck: bool) -> DriverError {
        self.started.notify_one();
        if stuck {
            std::future::pending::<()>().await;
        }
        self.stop.notified().await;
        DriverError::new(ErrorKind::Cancelled, "cancelled")
    }
}
#[async_trait]
impl Connection for Session {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Cancel(self.stop.clone()))
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        let server = self.server.lock().unwrap();
        if server.broken {
            Err(lost())
        } else {
            Ok(Some(server.open))
        }
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        if sql.starts_with("PANIC") {
            std::panic::resume_unwind(Box::new("fixture"));
        }
        let stuck = sql.starts_with("STUCK");
        if stuck || sql.starts_with("SLOW") || sql.starts_with("VACUUM") {
            let stuck = stuck || self.server.lock().unwrap().stuck;
            return Err(self.work_until_stopped(stuck).await);
        }
        self.server.lock().unwrap().run(sql)?;
        Ok(Box::new(Empty))
    }
    async fn apply_edit_stream(&mut self, _: EditStream) -> Result<EditBatchSummary> {
        let stuck = self.server.lock().unwrap().stuck;
        Err(self.work_until_stopped(stuck).await)
    }
    async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        Ok(Vec::new())
    }
    async fn commit(&mut self) -> Result<()> {
        self.server.lock().unwrap().end(true)
    }
    async fn rollback(&mut self) -> Result<()> {
        self.server.lock().unwrap().end(false)
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}
#[async_trait]
impl ResultCursor for Empty {
    fn columns(&self) -> &[Column] {
        &[]
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary::default()
    }
    async fn fetch_page_bounded(&mut self, _: PageSize, _: usize) -> Result<ResultPage> {
        Ok(ResultPage {
            index: 0,
            rows: Vec::new(),
            has_more: false,
        })
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

struct Fixture {
    engine: Engine,
    driver: FaultyDriver,
    file: tempfile::NamedTempFile,
    connection: ConnectionId,
}

#[derive(Debug, PartialEq, Eq)]
enum End {
    Finished { statements: u64, failed: u64 },
    Failed(ErrorKind, String),
}

impl Fixture {
    fn new() -> Self {
        let driver = FaultyDriver::default();
        let config = EngineConfig {
            cancellation_grace: Duration::from_millis(200),
            ..Default::default()
        };
        let mut engine = Engine::new(config, vec![Arc::new(driver.clone())]).unwrap();
        let connection = connect(&mut engine);
        Self {
            engine,
            driver,
            file: tempfile::NamedTempFile::new().unwrap(),
            connection,
        }
    }
    fn server(&self) -> std::sync::MutexGuard<'_, Server> {
        self.driver.server.lock().unwrap()
    }
    fn start(&mut self, mode: SqlFileMode, script: &str) -> ExportId {
        std::fs::write(self.file.path(), script).unwrap();
        self.engine
            .run_sql_file(
                self.connection,
                SqlFileRun {
                    file: self.file.path().into(),
                    dialect: SqlDialect::Standard,
                    mode,
                },
            )
            .unwrap()
    }
    fn wait_until_a_statement_runs(&self) {
        let started = self.driver.started.clone();
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(10), started.notified()).await
            })
            .unwrap();
    }
    fn end(&mut self) -> End {
        let event = until(&mut self.engine, |event| {
            matches!(
                event,
                Event::SqlFileFinished { .. }
                    | Event::SqlFileFailed { .. }
                    | Event::BackupFinished { .. }
                    | Event::BackupFailed { .. }
                    | Event::TableExportFinished { .. }
                    | Event::TableExportFailed { .. }
                    | Event::TableImportFinished { .. }
                    | Event::TableImportFailed { .. }
            )
        });
        match event {
            Event::SqlFileFinished {
                statements, failed, ..
            } => End::Finished { statements, failed },
            Event::SqlFileFailed { error, .. }
            | Event::BackupFailed { error, .. }
            | Event::TableExportFailed { error, .. }
            | Event::TableImportFailed { error, .. } => End::Failed(error.kind, error.message),
            other => panic!("{other:?}"),
        }
    }
    fn disconnected(&mut self) {
        let connection = self.connection;
        until(
            &mut self.engine,
            |event| matches!(event, Event::Disconnected { connection: id } if *id == connection),
        );
    }
    fn transaction(&mut self) -> bool {
        let Event::TransactionState { active, .. } = until(&mut self.engine, |event| {
            matches!(event, Event::TransactionState { .. })
        }) else {
            unreachable!()
        };
        active
    }
}

fn connect(engine: &mut Engine) -> ConnectionId {
    let connection = engine
        .connect(
            "faulty",
            ConnectionOptions::Sqlite {
                path: "faulty".into(),
                read_only: false,
            },
        )
        .unwrap();
    until(engine, |event| matches!(event, Event::Connected { .. }));
    connection
}

fn until(engine: &mut Engine, wanted: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(event) = engine.try_event() {
            if wanted(&event) {
                return event;
            }
            continue;
        }
        assert!(Instant::now() < deadline, "the engine sent no event");
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn scripts() -> Vec<[&'static str; 3]> {
    const WORDS: [&str; 3] = ["ADD", "BAD", "DROP"];
    WORDS
        .into_iter()
        .flat_map(|a| {
            WORDS
                .into_iter()
                .flat_map(move |b| WORDS.map(|c| [a, b, c]))
        })
        .collect()
}

fn check_end(mode: SqlFileMode, script: &[&str; 3], end: &End, server: &Server, context: &str) {
    let refused = script.iter().filter(|word| **word == "BAD").count() as u64;
    match end {
        End::Finished { statements, failed } => {
            assert!(!script.contains(&"DROP"), "{context}");
            assert_eq!(statements + failed, 3, "{context}");
            assert_eq!(*failed, refused, "{context}");
            assert_eq!(server.saved.len() as u64, *statements, "{context}");
            assert!(failed == &0 || mode == SqlFileMode::ContinueOnError);
        }
        End::Failed(ErrorKind::OutcomeUnknown, _) => {
            assert_eq!(mode, SqlFileMode::Transaction, "{context}");
            assert!(server.broken, "{context}");
            assert!(matches!(
                server.commit,
                Answer::LostBefore | Answer::LostAfter
            ));
        }
        End::Failed(kind, message) => {
            if mode == SqlFileMode::Transaction {
                assert!(server.saved.is_empty(), "{context}");
                let told_open = message.contains("Could not roll back the transaction");
                assert_eq!(server.open, told_open, "{context}: {message}");
            }
            assert_eq!(server.broken, *kind == ErrorKind::Disconnected, "{context}");
        }
    }
}

#[test]
fn each_fault_in_each_mode_ends_with_a_true_result() {
    const ANSWERS: [Answer; 4] = [
        Answer::Done,
        Answer::Refused,
        Answer::LostBefore,
        Answer::LostAfter,
    ];
    let mut fixture = Fixture::new();
    for mode in SqlFileMode::ALL {
        let answers = if mode == SqlFileMode::Transaction {
            &ANSWERS[..]
        } else {
            &ANSWERS[..1]
        };
        for script in scripts() {
            for commit in answers {
                for rollback in answers {
                    let context = format!("{mode:?} {script:?} {commit:?} {rollback:?}");
                    *fixture.server() = Server {
                        commit: *commit,
                        rollback: *rollback,
                        ..Default::default()
                    };
                    let text: String = script
                        .iter()
                        .enumerate()
                        .map(|(line, word)| format!("{word} {line};\n"))
                        .collect();
                    fixture.start(mode, &text);
                    let end = fixture.end();
                    check_end(mode, &script, &end, &fixture.server(), &context);
                    let broken = fixture.server().broken;
                    if broken {
                        fixture.disconnected();
                        fixture.connection = connect(&mut fixture.engine);
                    } else {
                        let open = fixture.server().open;
                        assert_eq!(fixture.transaction(), open, "{context}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_lost_connection_stops_a_file_that_continues_after_errors() {
    let mut fixture = Fixture::new();
    fixture.start(SqlFileMode::ContinueOnError, "ADD 1;\nDROP 2;\nADD 3;\n");
    assert_eq!(
        fixture.end(),
        End::Failed(
            ErrorKind::Disconnected,
            "Line 2: The server closed the connection.".into()
        )
    );
    fixture.disconnected();
}

#[test]
fn a_cancel_stops_the_running_statement_and_rolls_back() {
    let mut fixture = Fixture::new();
    let run = fixture.start(SqlFileMode::Transaction, "ADD 1;\nSLOW 2;\n");
    fixture.wait_until_a_statement_runs();
    fixture.engine.cancel_export(run).unwrap();
    let End::Failed(kind, message) = fixture.end() else {
        panic!("a cancelled run must not finish");
    };
    assert_eq!(kind, ErrorKind::Cancelled);
    assert!(
        message.ends_with("The transaction was rolled back."),
        "{message}"
    );
    assert!(fixture.server().saved.is_empty());
    assert!(!fixture.transaction());
}

#[test]
fn a_closed_connection_or_a_stuck_server_always_ends_the_run() {
    for (script, close) in [("SLOW 1;", true), ("STUCK 1;", true), ("STUCK 1;", false)] {
        for mode in SqlFileMode::ALL {
            let mut fixture = Fixture::new();
            let run = fixture.start(mode, script);
            fixture.wait_until_a_statement_runs();
            if close {
                fixture.engine.disconnect(fixture.connection).unwrap();
            } else {
                fixture.engine.cancel_export(run).unwrap();
            }
            let end = fixture.end();
            assert!(
                matches!(end, End::Failed(ErrorKind::Disconnected, _)),
                "{script} {mode:?}: {end:?}"
            );
            fixture.disconnected();
        }
    }
}

#[test]
fn a_transaction_that_the_file_leaves_open_is_shown() {
    let mut fixture = Fixture::new();
    fixture.start(SqlFileMode::StopOnError, "BEGIN;\nADD 1;\n");
    assert_eq!(
        fixture.end(),
        End::Finished {
            statements: 2,
            failed: 0
        }
    );
    assert!(fixture.transaction());
    fixture.start(SqlFileMode::Transaction, "ADD 2;\n");
    let End::Failed(kind, message) = fixture.end() else {
        panic!("a run must not join the open transaction");
    };
    assert_eq!(kind, ErrorKind::InvalidInput);
    assert!(message.contains("open transaction"), "{message}");
    assert!(fixture.server().open);
    assert_eq!(fixture.server().pending, ["ADD 1"]);
}

#[derive(Clone, Copy, Debug)]
enum Job {
    Export,
    Import,
    Backup,
}

fn start_job(fixture: &mut Fixture, job: Job, folder: &std::path::Path) -> ExportId {
    let connection = fixture.connection;
    let engine = &mut fixture.engine;
    match job {
        Job::Export => engine
            .export_tables(
                connection,
                vec![TableExportTarget {
                    object: ObjectId("t".into()),
                    label: "t".into(),
                    destination: folder.join("t.json"),
                    drop: None,
                    structure: false,
                    data: Some(TableExportData {
                        source: TableExportSource::Statement("SLOW export".into()),
                        format: ExportFormat::Json,
                    }),
                }],
            )
            .unwrap(),
        Job::Import => {
            let path = folder.join("rows.json");
            std::fs::write(&path, r#"[{"id": 1}, {"id": 2}]"#).unwrap();
            engine
                .import_table(
                    connection,
                    TableImportRequest {
                        driver: GridEditDriver::Sqlite,
                        file: ImportFile {
                            path,
                            format: ImportFileFormat::Json,
                            encoding: ImportEncoding::Utf8,
                        },
                        target: TableImportTarget::New {
                            qualified_name: "\"t\"".into(),
                        },
                        mapping: vec![ImportMapping {
                            target: "id".into(),
                            source: 0,
                        }],
                        conflict: ImportConflict::Stop,
                    },
                )
                .unwrap()
        }
        Job::Backup => {
            let file = folder.join("backup.db");
            let request =
                BackupRequest::new(BackupDirection::Backup, file.to_str().unwrap(), "", &[])
                    .unwrap();
            engine.start_backup(connection, request).unwrap()
        }
    }
}

#[test]
fn a_cancel_or_a_closed_connection_ends_each_job() {
    for job in [Job::Export, Job::Import, Job::Backup] {
        for (stuck, close) in [(false, false), (false, true), (true, false), (true, true)] {
            if stuck && !close && matches!(job, Job::Import) {
                continue;
            }
            let context = format!("{job:?}, stuck {stuck}, close {close}");
            let folder = tempfile::tempdir().unwrap();
            let mut fixture = Fixture::new();
            fixture.server().stuck = stuck;
            let run = start_job(&mut fixture, job, folder.path());
            fixture.wait_until_a_statement_runs();
            if close {
                fixture.engine.disconnect(fixture.connection).unwrap();
            } else {
                fixture.engine.cancel_export(run).unwrap();
            }
            let end = fixture.end();
            let expected = if stuck || close {
                ErrorKind::Disconnected
            } else {
                ErrorKind::Cancelled
            };
            assert!(
                matches!(&end, End::Failed(kind, _) if *kind == expected),
                "{context}: {end:?}"
            );
            if stuck || close {
                fixture.disconnected();
            }
        }
    }
}

#[test]
fn a_job_that_an_internal_fault_stops_ends_with_a_failure() {
    let mut fixture = Fixture::new();
    fixture.start(SqlFileMode::StopOnError, "ADD 1;\nPANIC 2;\n");
    let end = fixture.end();
    assert!(
        matches!(end, End::Failed(ErrorKind::Disconnected, _)),
        "{end:?}"
    );
    fixture.disconnected();
}

#[test]
fn a_job_that_waits_when_the_connection_closes_ends_with_a_failure() {
    for job in [Job::Export, Job::Import, Job::Backup] {
        let folder = tempfile::tempdir().unwrap();
        let mut fixture = Fixture::new();
        fixture
            .engine
            .execute(
                fixture.connection,
                "STUCK query".into(),
                QueryOptions::default(),
            )
            .unwrap();
        fixture.wait_until_a_statement_runs();
        start_job(&mut fixture, job, folder.path());
        fixture.engine.disconnect(fixture.connection).unwrap();
        let end = fixture.end();
        assert!(
            matches!(end, End::Failed(ErrorKind::Disconnected, _)),
            "{job:?}: {end:?}"
        );
        fixture.disconnected();
    }
}
