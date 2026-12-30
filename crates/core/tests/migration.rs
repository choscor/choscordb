use async_trait::async_trait;
use choscordb_core::{
    Engine, EngineConfig, Event, ExportId, MigrationRequest, SubmitError, TableExportObject,
};
use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Tables = BTreeMap<String, u64>;

const UNCHANGED: &str = "The target database did not change.";
const ALL_OR_NONE: &str = "has all of the new tables or none of them.";
const LEFT: &str = "drop them: ";
const USER_TABLE: &str = "customers";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Refused,
    LostBefore,
    LostAfter,
    Cancelled,
    LosesOneRow,
}

#[derive(Default)]
struct Server {
    tables: Tables,
    before: Option<Tables>,
    lost: bool,
    steps: Vec<String>,
    faults: Vec<(usize, Fault)>,
    cancel: bool,
}

type Shared = Arc<Mutex<Server>>;

struct FakeDriver {
    id: &'static str,
    server: Shared,
}
struct Session(Shared);
struct Cancel;
struct Cursor(Vec<Row>);

fn lost() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "The server closed the connection.")
}

fn refused() -> DriverError {
    DriverError::new(ErrorKind::Query, "The server refused the statement.")
}

fn name_after<'a>(sql: &'a str, words: &str) -> Option<&'a str> {
    let rest = &sql[sql.find(words)? + words.len()..];
    let name = rest.split([' ', '(']).next()?;
    Some(name.trim_matches(['"', '`', '[', ']', '\'']))
}

impl Server {
    fn lose(&mut self) -> DriverError {
        self.lost = true;
        if let Some(before) = self.before.take() {
            self.tables = before;
        }
        lost()
    }

    fn step(&mut self, sql: &str) -> Result<Vec<Row>> {
        if self.lost {
            return Err(lost());
        }
        let number = self.steps.len();
        self.steps.push(sql.to_owned());
        let fault = self.faults.iter().find(|(at, _)| *at == number);
        match fault.map(|(_, fault)| *fault) {
            Some(Fault::Refused) => Err(refused()),
            Some(Fault::LostBefore) => Err(self.lose()),
            Some(Fault::LostAfter) => {
                self.apply(sql)?;
                Err(self.lose())
            }
            Some(Fault::Cancelled) => {
                self.cancel = true;
                self.apply(sql)
            }
            Some(Fault::LosesOneRow) => {
                let answer = self.apply(sql);
                if let Some(name) = name_after(sql, "INSERT INTO ") {
                    *self.tables.get_mut(name).ok_or_else(refused)? -= 1;
                }
                answer
            }
            None => self.apply(sql),
        }
    }

    fn apply(&mut self, sql: &str) -> Result<Vec<Row>> {
        match sql {
            "COMMIT" => self.before = None,
            "ROLLBACK" => {
                if let Some(before) = self.before.take() {
                    self.tables = before;
                }
            }
            _ if sql.contains("@@SESSION") => {
                let text = |text: &str| Value::Text(text.into());
                return Ok(vec![vec![text("SYSTEM"), text("ANSI"), Value::Integer(1)]]);
            }
            _ if sql.contains("NLS_CHARACTERSET") => {
                return Ok(vec![vec![Value::Text("AL32UTF8".into())]]);
            }
            _ if sql.starts_with("SET ") => {}
            _ if sql.contains("INSERT INTO ") => {
                let name = name_after(sql, "INSERT INTO ").unwrap_or_default();
                let inserts = sql.matches("INSERT INTO ").count();
                let rows = (inserts + sql.matches("), (").count()) as u64;
                *self.tables.get_mut(name).ok_or_else(refused)? += rows;
            }
            _ if sql.starts_with("BEGIN") => self.before = Some(self.tables.clone()),
            _ if sql.starts_with("CREATE TABLE ") => {
                let name = name_after(sql, "CREATE TABLE ").unwrap_or_default();
                if self.tables.insert(name.into(), 0).is_some() {
                    return Err(refused());
                }
            }
            _ if sql.starts_with("DROP TABLE ") => {
                let name = name_after(sql, "DROP TABLE ").unwrap_or_default();
                self.tables.remove(name).ok_or_else(refused)?;
            }
            _ if sql.starts_with("SELECT") => {
                let name = name_after(sql, "FROM ").unwrap_or_default();
                let rows = *self.tables.get(name).ok_or_else(refused)?;
                return Ok(vec![vec![Value::Integer(rows as i64)]]);
            }
            _ if sql.starts_with("ALTER TABLE ") => {}
            _ => panic!("unexpected statement {sql}"),
        }
        Ok(Vec::new())
    }
}

#[async_trait]
impl CancelHandle for Cancel {
    async fn cancel(&self) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl DatabaseDriver for FakeDriver {
    fn id(&self) -> &'static str {
        self.id
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
        Ok(Box::new(Session(self.server.clone())))
    }
}

impl Session {
    async fn step(&mut self, sql: &str) -> Result<Vec<Row>> {
        let answer = self.0.lock().unwrap().step(sql);
        while self.0.lock().unwrap().cancel {
            tokio::time::sleep(Duration::from_micros(200)).await;
        }
        answer
    }
}

#[async_trait]
impl Connection for Session {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Cancel)
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        let server = self.0.lock().unwrap();
        Ok(Some(server.before.is_some()))
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        Ok(Box::new(Cursor(self.step(sql).await?)))
    }
    async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        Ok(Vec::new())
    }
    async fn commit(&mut self) -> Result<()> {
        self.step("COMMIT").await.map(|_| ())
    }
    async fn rollback(&mut self) -> Result<()> {
        self.step("ROLLBACK").await.map(|_| ())
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl ResultCursor for Cursor {
    fn columns(&self) -> &[Column] {
        &[]
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary::default()
    }
    async fn fetch_page_bounded(&mut self, _: PageSize, _: usize) -> Result<ResultPage> {
        Ok(ResultPage {
            index: 0,
            rows: std::mem::take(&mut self.0),
            has_more: false,
        })
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

fn until(engine: &mut Engine, mut wanted: impl FnMut(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match engine.try_event() {
            Some(event) if wanted(&event) => return event,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_micros(200)),
        }
        assert!(Instant::now() < deadline, "the engine sent no event");
    }
}

fn connect(engine: &mut Engine, driver: &str, path: &Path) -> ConnectionId {
    let options = ConnectionOptions::Sqlite {
        path: path.into(),
        read_only: false,
    };
    let connection = engine.connect(driver, options).unwrap();
    until(engine, |event| matches!(event, Event::Connected { .. }));
    connection
}

fn apply(engine: &mut Engine, connection: ConnectionId, statements: &[&str]) {
    let statements = statements.iter().map(|sql| (*sql).to_owned()).collect();
    engine.apply_ddl(connection, statements, 5).unwrap();
    let event = until(engine, |event| {
        matches!(event, Event::EditApplied { .. } | Event::EditFailed { .. })
    });
    assert!(matches!(event, Event::EditApplied { .. }), "{event:?}");
}

fn number(engine: &mut Engine, connection: ConnectionId, sql: &str) -> i64 {
    let options = QueryOptions {
        auto_commit: true,
        ..Default::default()
    };
    let query = engine.execute(connection, sql.into(), options).unwrap();
    until(engine, |event| matches!(event, Event::Schema { .. }));
    engine.fetch_page(query).unwrap();
    let event = until(engine, |event| matches!(event, Event::Page { .. }));
    let Event::Page { page, .. } = event else {
        unreachable!()
    };
    match page.rows[0][0] {
        Value::Integer(number) => number,
        ref other => panic!("{other:?}"),
    }
}

fn request(tables: &[&str]) -> MigrationRequest {
    let table = |name: &&str| TableExportObject {
        object_id: format!("[\"main\",\"{name}\"]"),
        qualified_name: format!("\"main\".\"{name}\""),
        kind: "table".into(),
        relation_subtype: String::new(),
    };
    MigrationRequest {
        tables: tables.iter().map(table).collect(),
    }
}

fn ended(event: &Event, run: ExportId) -> bool {
    matches!(event, Event::MigrationFinished { run: done, .. } | Event::MigrationFailed { run: done, .. } if *done == run)
}

type Ended = std::result::Result<(u64, u64, Vec<String>), DriverError>;

fn outcome(event: Event) -> Ended {
    match event {
        Event::MigrationFinished {
            tables,
            rows,
            notes,
            ..
        } => Ok((tables, rows, notes)),
        Event::MigrationFailed { error, .. } => Err(error),
        other => panic!("{other:?}"),
    }
}

const SHOP: [&str; 5] = [
    "CREATE TABLE orders (id INTEGER PRIMARY KEY, person INTEGER REFERENCES people(id), note TEXT)",
    "CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT NOT NULL)",
    "INSERT INTO people VALUES (1, 'An'), (2, 'Binh')",
    "INSERT INTO orders VALUES (1, 1, 'a'), (2, 2, 'b'), (3, 2, NULL)",
    "CREATE TABLE empty (id INTEGER PRIMARY KEY)",
];

struct Trial {
    id: &'static str,
    engine: Engine,
    server: Shared,
    source: ConnectionId,
    target: ConnectionId,
    _folder: tempfile::TempDir,
}

impl Trial {
    fn new(id: &'static str) -> Self {
        let server = Shared::default();
        server.lock().unwrap().tables.insert(USER_TABLE.into(), 9);
        let driver = FakeDriver {
            id,
            server: server.clone(),
        };
        let config = EngineConfig {
            cancellation_grace: Duration::from_millis(500),
            ..Default::default()
        };
        let drivers: Vec<Arc<dyn DatabaseDriver>> = vec![Arc::new(SqliteDriver), Arc::new(driver)];
        let mut engine = Engine::new(config, drivers).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let source = connect(&mut engine, "sqlite", &folder.path().join("shop.db"));
        apply(&mut engine, source, &SHOP);
        let target = connect(&mut engine, id, Path::new("fake"));
        Self {
            id,
            engine,
            server,
            source,
            target,
            _folder: folder,
        }
    }

    fn run(&mut self, faults: Vec<(usize, Fault)>) -> (Ended, Tables, usize) {
        {
            let mut server = self.server.lock().unwrap();
            server.steps.clear();
            server.faults = faults;
            server.tables.retain(|name, _| name == USER_TABLE);
        }
        self.server.lock().unwrap().lost = false;
        let old = std::mem::replace(
            &mut self.target,
            connect(&mut self.engine, self.id, Path::new("fake")),
        );
        if self.engine.disconnect(old).is_ok() {
            until(
                &mut self.engine,
                |event| matches!(event, Event::Disconnected { connection } if *connection == old),
            );
        }
        let run = self
            .engine
            .start_migration(self.source, self.target, request(&["orders", "people"]))
            .unwrap();
        let server = self.server.clone();
        let engine = &mut self.engine;
        let deadline = Instant::now() + Duration::from_secs(20);
        let event = loop {
            if server.lock().unwrap().cancel {
                engine.cancel_export(run).unwrap();
                server.lock().unwrap().cancel = false;
            }
            match engine.try_event() {
                Some(event) if ended(&event, run) => break event,
                Some(_) => {}
                None => std::thread::sleep(Duration::from_micros(100)),
            }
            assert!(Instant::now() < deadline, "the copy did not end");
        };
        let server = server.lock().unwrap();
        (outcome(event), server.tables.clone(), server.steps.len())
    }
}

fn tables(rows: &[(&str, u64)]) -> Tables {
    rows.iter()
        .map(|(name, rows)| ((*name).to_owned(), *rows))
        .collect()
}

fn problem(ended: &Ended, after: &Tables) -> Option<String> {
    let before = tables(&[(USER_TABLE, 9)]);
    let complete = tables(&[(USER_TABLE, 9), ("orders", 3), ("people", 2)]);
    let correct = match ended {
        Ok(_) => *after == complete,
        Err(error) if error.message.ends_with(UNCHANGED) => *after == before,
        Err(error) if error.message.ends_with(ALL_OR_NONE) => {
            *after == before || *after == complete
        }
        Err(error) => error.message.rsplit_once(LEFT).is_some_and(|(_, named)| {
            let named = named.trim_end_matches('.').split(", ");
            let named: Vec<&str> = named
                .filter_map(|name| name.split('.').next_back())
                .collect();
            let left = after.keys().filter(|name| *name != USER_TABLE);
            after.get(USER_TABLE) == Some(&9) && left.clone().all(|name| named.contains(&&**name))
        }),
    };
    (!correct).then(|| format!("{ended:?} but the server has {after:?}"))
}

fn no_fault_pair_hides_a_partial_copy(id: &'static str) {
    const FAULTS: [Fault; 5] = [
        Fault::Refused,
        Fault::LostBefore,
        Fault::LostAfter,
        Fault::Cancelled,
        Fault::LosesOneRow,
    ];
    let mut trial = Trial::new(id);
    let (clean, after, steps) = trial.run(Vec::new());
    assert!(matches!(clean, Ok((2, 5, _))), "{clean:?}");
    assert_eq!(problem(&clean, &after), None);
    let mut problems = Vec::new();
    for first in 0..steps {
        for fault in FAULTS {
            let (ended, after, used) = trial.run(vec![(first, fault)]);
            let check = |faults: String, ended: &Ended, after: &Tables| {
                problem(ended, after).map(|problem| format!("{id} {faults}: {problem}"))
            };
            problems.extend(check(format!("{first} {fault:?}"), &ended, &after));
            for second in first + 1..used {
                for other in FAULTS {
                    let (ended, after, _) = trial.run(vec![(first, fault), (second, other)]);
                    let faults = format!("{first} {fault:?}, {second} {other:?}");
                    problems.extend(check(faults, &ended, &after));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_fault_in_mysql_never_hides_a_partial_copy() {
    no_fault_pair_hides_a_partial_copy("mysql");
}

#[test]
fn a_fault_in_oracle_never_hides_a_partial_copy() {
    no_fault_pair_hides_a_partial_copy("oracle");
}

#[test]
fn a_fault_in_clickhouse_never_hides_a_partial_copy() {
    no_fault_pair_hides_a_partial_copy("clickhouse");
}

#[test]
fn a_fault_in_postgres_never_hides_a_partial_copy() {
    no_fault_pair_hides_a_partial_copy("postgres");
}

#[test]
fn a_fault_in_sql_server_never_hides_a_partial_copy() {
    no_fault_pair_hides_a_partial_copy("sqlserver");
}

#[test]
fn a_rollback_that_fails_closes_the_target_session() {
    let mut trial = Trial::new("postgres");
    let (_, _, steps) = trial.run(Vec::new());
    let commit = steps - 1;
    let faults = vec![(commit, Fault::Refused), (steps, Fault::Refused)];
    let (ended, _, _) = trial.run(faults);
    assert!(ended.unwrap_err().message.ends_with(UNCHANGED));
    let target = trial.target;
    until(
        &mut trial.engine,
        |event| matches!(event, Event::Disconnected { connection } if *connection == target),
    );
}

struct Files {
    engine: Engine,
    source: ConnectionId,
    target: ConnectionId,
    _folder: tempfile::TempDir,
}

fn files(statements: &[&str]) -> Files {
    let mut engine = Engine::new(EngineConfig::default(), vec![Arc::new(SqliteDriver)]).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let source = connect(&mut engine, "sqlite", &folder.path().join("source.db"));
    let target = connect(&mut engine, "sqlite", &folder.path().join("target.db"));
    apply(&mut engine, source, statements);
    Files {
        engine,
        source,
        target,
        _folder: folder,
    }
}

impl Files {
    fn start(&mut self, tables: &[&str]) -> ExportId {
        self.engine
            .start_migration(self.source, self.target, request(tables))
            .unwrap()
    }
    fn copy(&mut self, tables: &[&str]) -> Ended {
        let run = self.start(tables);
        outcome(until(&mut self.engine, |event| ended(event, run)))
    }
    fn target_tables(&mut self) -> i64 {
        let sql = "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'";
        number(&mut self.engine, self.target, sql)
    }
}

#[test]
fn a_copy_keeps_rows_keys_and_foreign_keys() {
    let mut files = files(&SHOP);
    let copied = files.copy(&["orders", "people", "empty"]);
    assert!(
        matches!(&copied, Ok((3, 5, notes)) if notes.is_empty()),
        "{copied:?}"
    );
    let target = files.target;
    let mut count = |sql: &str| number(&mut files.engine, target, sql);
    assert_eq!(
        count("SELECT COUNT(*) FROM orders JOIN people ON people.id = person"),
        3
    );
    assert_eq!(count("SELECT COUNT(*) FROM orders WHERE note IS NULL"), 1);
    assert_eq!(
        count("SELECT COUNT(*) FROM pragma_foreign_key_list('orders') WHERE \"table\" = 'people'"),
        1
    );
    assert_eq!(
        count("SELECT pk FROM pragma_table_info('people') WHERE name = 'id'"),
        1
    );
}

#[test]
fn a_foreign_key_to_a_table_outside_the_copy_is_named() {
    let mut files = files(&SHOP);
    let (_, _, notes) = files.copy(&["orders"]).unwrap();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].contains("its target table is not in the copy"),
        "{notes:?}"
    );
}

#[test]
fn a_table_that_exists_is_not_changed() {
    let mut files = files(&SHOP);
    let target = files.target;
    apply(
        &mut files.engine,
        target,
        &[
            "CREATE TABLE people (kept TEXT)",
            "INSERT INTO people VALUES ('mine')",
        ],
    );
    let error = files.copy(&["orders", "people"]).unwrap_err();
    assert!(error.message.contains("already has \"people\""), "{error}");
    assert!(error.message.ends_with(UNCHANGED), "{error}");
    let kept = "SELECT COUNT(*) FROM people WHERE kept = 'mine'";
    assert_eq!(number(&mut files.engine, target, kept), 1);
    assert_eq!(files.target_tables(), 1);
}

#[test]
fn a_value_that_would_change_removes_the_new_tables_and_names_the_place() {
    for id in ["mysql", "postgres"] {
        let mut trial = Trial::new(id);
        apply(
            &mut trial.engine,
            trial.source,
            &[
                "ALTER TABLE people ADD day DATE",
                "UPDATE people SET day = 'soon' WHERE id = 2",
            ],
        );
        let (ended, after, _) = trial.run(Vec::new());
        assert_eq!(problem(&ended, &after), None);
        let message = ended.unwrap_err().message;
        let place = "Could not copy row 2 of main.people, column day.";
        assert!(message.starts_with(place), "{message}");
    }
}

#[test]
fn an_open_transaction_on_either_side_stops_the_copy_before_it_starts() {
    for source_side in [true, false] {
        let mut files = files(&SHOP);
        let connection = if source_side {
            files.source
        } else {
            files.target
        };
        let query = files
            .engine
            .execute(connection, "BEGIN".into(), QueryOptions::default())
            .unwrap();
        until(&mut files.engine, |event| {
            matches!(event, Event::Schema { .. })
        });
        files.engine.fetch_page(query).unwrap();
        until(
            &mut files.engine,
            |event| matches!(event, Event::QueryFinished { query: done, .. } if *done == query),
        );
        let error = files.copy(&["people"]).unwrap_err();
        let side = if source_side { "source" } else { "target" };
        let wanted = format!("open transaction of the {side} connection");
        assert!(error.message.contains(&wanted), "{error}");
        assert_eq!(error.kind, ErrorKind::InvalidInput);
    }
}

const LARGE: [&str; 2] = [
    "CREATE TABLE large (id INTEGER PRIMARY KEY, body TEXT)",
    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60000) INSERT INTO large SELECT i, hex(zeroblob(200)) FROM n",
];

fn wait_for_progress(files: &mut Files) {
    until(
        &mut files.engine,
        |event| matches!(event, Event::MigrationProgress { rows, .. } if *rows > 0),
    );
}

#[test]
fn a_cancelled_copy_leaves_nothing_and_both_connections_stay_usable() {
    let mut files = files(&LARGE);
    let run = files.start(&["large"]);
    assert!(matches!(
        files
            .engine
            .start_migration(files.source, files.target, request(&["large"])),
        Err(SubmitError::ResourceLimit)
    ));
    wait_for_progress(&mut files);
    files.engine.cancel_export(run).unwrap();
    let error = outcome(until(&mut files.engine, |event| ended(event, run))).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert!(error.message.ends_with(UNCHANGED), "{error}");
    assert_eq!(files.target_tables(), 0);
    let source = files.source;
    assert_eq!(
        number(&mut files.engine, source, "SELECT COUNT(*) FROM large"),
        60_000
    );
}

#[test]
fn a_source_that_closes_halfway_leaves_nothing_in_the_target() {
    let mut files = files(&LARGE);
    let run = files.start(&["large"]);
    wait_for_progress(&mut files);
    files.engine.disconnect(files.source).unwrap();
    let error = outcome(until(&mut files.engine, |event| ended(event, run))).unwrap_err();
    assert!(error.message.to_lowercase().contains("source"), "{error}");
    assert!(error.message.ends_with(UNCHANGED), "{error}");
    assert_eq!(files.target_tables(), 0);
}

#[test]
fn a_target_that_closes_halfway_reports_the_failure_before_it_disconnects() {
    let mut files = files(&LARGE);
    let run = files.start(&["large"]);
    wait_for_progress(&mut files);
    let target = files.target;
    files.engine.disconnect(target).unwrap();
    let mut closed = false;
    let event = until(&mut files.engine, |event| {
        closed |= matches!(event, Event::Disconnected { connection } if *connection == target);
        ended(event, run)
    });
    assert!(outcome(event).is_err());
    assert!(
        !closed,
        "the connection closed before the copy reported its end"
    );
    let source = files.source;
    assert_eq!(
        number(&mut files.engine, source, "SELECT COUNT(*) FROM large"),
        60_000
    );
}

#[test]
fn a_copy_needs_two_connections_and_a_table() {
    let mut files = files(&SHOP);
    let (source, target) = (files.source, files.target);
    for (target, tables) in [(source, &["people"][..]), (target, &[][..])] {
        let started = files
            .engine
            .start_migration(source, target, request(tables));
        assert!(matches!(started, Err(SubmitError::InvalidInput)));
    }
}
