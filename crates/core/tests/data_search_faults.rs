use async_trait::async_trait;
use choscordb_core::{Engine, EngineConfig, Event, SubmitError, data_search_machine::SearchPhase};
use choscordb_driver_api::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;
#[path = "support/search.rs"]
mod search;
use search::{Found, contains, hit, until, wait};

#[derive(Default)]
struct Server {
    started: Notify,
    sessions: AtomicU32,
    open: AtomicU32,
    refuse_sessions: AtomicBool,
    hold_sessions: AtomicBool,
}
#[derive(Clone, Default)]
struct FakeDriver(Arc<Server>, &'static [&'static str]);
struct Session {
    driver: FakeDriver,
    stop: Arc<Notify>,
}
struct Cancel(Arc<Notify>);
struct Rows {
    columns: Vec<Column>,
    rows: Vec<Row>,
}
struct Dialect;

fn error(kind: ErrorKind, message: &str) -> DriverError {
    DriverError::new(kind, message)
}
fn text(value: &str) -> Value {
    Value::Text(value.into())
}

impl SearchDialect for Dialect {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Sqlite
    }
    fn tables_sql(&self, _: &SearchScope) -> Result<String> {
        Ok("CATALOG".into())
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        ObjectId(table.name.clone())
    }
    fn class(&self, _: &str) -> SearchClass {
        SearchClass::Text
    }
    fn text(&self, column: &str, _: SearchClass, _: &str) -> String {
        column.into()
    }
    fn contains(&self, text: &str, _: &str, _: bool) -> Result<String> {
        Ok(text.into())
    }
    fn position(&self, _: &str, _: &str, _: bool) -> Result<String> {
        Ok("1".into())
    }
}
#[async_trait]
impl DatabaseDriver for FakeDriver {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    fn search_dialect(&self) -> Option<&'static dyn SearchDialect> {
        Some(&Dialect)
    }
    async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
        self.open().await
    }
}
#[async_trait]
impl SessionOpener for FakeDriver {
    async fn open(&self) -> Result<Box<dyn Connection>> {
        if self.0.refuse_sessions.load(Ordering::SeqCst) {
            return Err(error(
                ErrorKind::Connection,
                "The server refused a session.",
            ));
        }
        if self.0.hold_sessions.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        self.0.sessions.fetch_add(1, Ordering::SeqCst);
        self.0.open.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Session {
            driver: self.clone(),
            stop: Arc::default(),
        }))
    }
}
#[async_trait]
impl CancelHandle for Cancel {
    async fn cancel(&self) -> Result<()> {
        self.0.notify_one();
        Ok(())
    }
}
impl Session {
    async fn rows(&self, sql: &str) -> Result<Vec<Row>> {
        if sql == "CATALOG" {
            let tables = self.driver.1.iter();
            return Ok(tables
                .map(|name| {
                    let fields = ["s", name, "table", "1", "", "note", "text", "0", ""];
                    fields.map(text).into()
                })
                .collect());
        }
        if sql.contains("\"stuck") || sql.contains("\"slow") {
            self.driver.0.started.notify_one();
        }
        if sql.contains("\"stuck") {
            std::future::pending::<()>().await;
        }
        if sql.contains("\"slow") {
            self.stop.notified().await;
            return Err(error(ErrorKind::Query, "canceling statement"));
        }
        if sql.contains("\"refused") {
            return Err(error(ErrorKind::Query, "permission denied"));
        }
        if sql.contains("\"lost_for_good") {
            self.driver.0.refuse_sessions.store(true, Ordering::SeqCst);
        }
        if sql.contains("\"lost_and_held") {
            self.driver.0.hold_sessions.store(true, Ordering::SeqCst);
        }
        if sql.contains("\"lost") {
            return Err(error(
                ErrorKind::Disconnected,
                "The server closed the connection.",
            ));
        }
        if sql.contains("\"panic") {
            std::panic::resume_unwind(Box::new("fixture"));
        }
        Ok(vec![vec![text("ada")]])
    }
}
#[async_trait]
impl Connection for Session {
    fn sibling_sessions(&self) -> Option<Arc<dyn SessionOpener>> {
        Some(Arc::new(self.driver.clone()))
    }
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Cancel(self.stop.clone()))
    }
    async fn transaction_state(&mut self) -> Result<Option<bool>> {
        Ok(Some(false))
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        let rows = self.rows(sql).await?;
        let columns = Vec::new();
        Ok(Box::new(Rows { columns, rows }))
    }
    async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        Ok(Vec::new())
    }
    async fn commit(&mut self) -> Result<()> {
        Ok(())
    }
    async fn rollback(&mut self) -> Result<()> {
        Ok(())
    }
    async fn close(&mut self) -> Result<()> {
        self.driver.0.open.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    }
}
#[async_trait]
impl ResultCursor for Rows {
    fn columns(&self) -> &[Column] {
        &self.columns
    }
    fn summary(&self) -> QuerySummary {
        QuerySummary::default()
    }
    async fn fetch_page_bounded(&mut self, _: PageSize, _: usize) -> Result<ResultPage> {
        Ok(ResultPage {
            index: 0,
            rows: std::mem::take(&mut self.rows),
            has_more: false,
        })
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

struct Fixture {
    engine: Engine,
    server: Arc<Server>,
    connection: ConnectionId,
}

impl Fixture {
    fn new(tables: &'static [&'static str]) -> Self {
        let driver = FakeDriver(Arc::default(), tables);
        let server = driver.0.clone();
        let config = EngineConfig {
            cancellation_grace: Duration::from_millis(100),
            ..Default::default()
        };
        let mut engine = Engine::new(config, vec![Arc::new(driver)]).unwrap();
        let options = ConnectionOptions::Sqlite {
            path: "unused".into(),
            read_only: false,
        };
        let connection = engine.connect("fake", options).unwrap();
        until(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        Self {
            engine,
            server,
            connection,
        }
    }
    fn start(&mut self) -> choscordb_core::ExportId {
        self.engine
            .start_data_search(self.connection, contains("ada"))
            .unwrap()
    }
    fn search_with_a_time_limit(&mut self) -> Found {
        let request = choscordb_core::DataSearchRequest {
            time_limit_seconds: 1,
            ..contains("ada")
        };
        search::run(&mut self.engine, self.connection, request)
    }
    fn wait_until_a_table_is_read(&self) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime
            .block_on(async {
                let started = self.server.started.notified();
                tokio::time::timeout(Duration::from_secs(10), started).await
            })
            .unwrap();
    }
    fn assert_only_the_first_session_stays_open(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while self.server.open.load(Ordering::SeqCst) > 1 {
            assert!(std::time::Instant::now() < deadline, "a session leaked");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn assert_each_table_has_an_outcome(found: &Found) {
    assert_eq!(
        found.status.searched + found.gaps.len(),
        found.status.tables,
        "{found:?}"
    );
}

#[test]
fn a_refused_table_and_a_time_out_do_not_stop_the_search_and_are_named() {
    let mut fixture = Fixture::new(&["one", "refused", "slow", "two"]);
    let found = fixture.search_with_a_time_limit();
    assert_eq!(found.status.phase, SearchPhase::Incomplete);
    let expected = |table: &str| hit(table, "note", "ada", "");
    assert_eq!(found.matches, [expected("s.one"), expected("s.two")]);
    assert_eq!(
        found.gaps,
        [
            ("s.refused".into(), "permission denied".into()),
            (
                "s.slow".into(),
                "Not finished in the time limit of 1 second.".into()
            ),
        ]
    );
    assert_eq!(
        found.status.text,
        "Not complete · Searched 2 of 4 tables · 2 matches · 2 tables not finished"
    );
    assert_each_table_has_an_outcome(&found);
    fixture.assert_only_the_first_session_stays_open();
}

#[test]
fn a_lost_or_stuck_session_is_replaced_and_its_table_is_named() {
    let mut fixture = Fixture::new(&["one", "lost", "stuck", "two"]);
    let found = fixture.search_with_a_time_limit();
    assert_eq!(found.status.phase, SearchPhase::Incomplete);
    assert_eq!(found.matches.len(), 2);
    assert!(
        found
            .gaps
            .iter()
            .all(|gap| gap.1.starts_with("The connection was lost: "))
    );
    assert_each_table_has_an_outcome(&found);
    assert_eq!(fixture.server.sessions.load(Ordering::SeqCst), 4);
    fixture.assert_only_the_first_session_stays_open();
}

#[test]
fn a_cancel_ends_a_running_or_stuck_table_and_names_each_table_that_is_left() {
    for tables in [
        &["one", "slow", "two", "three"],
        &["one", "stuck", "two", "three"],
    ] {
        let mut fixture = Fixture::new(tables);
        let search = fixture.start();
        fixture.wait_until_a_table_is_read();
        fixture.engine.cancel_export(search).unwrap();
        let found = wait(&mut fixture.engine);
        assert_eq!(found.status.phase, SearchPhase::Cancelled);
        assert_eq!(
            found.status.text,
            "Cancelled · Searched 1 of 4 tables · 1 match"
        );
        assert_eq!(found.gaps.len(), 3);
        assert_each_table_has_an_outcome(&found);
        assert_eq!(
            fixture.engine.cancel_export(search),
            Err(SubmitError::StaleHandle)
        );
        fixture.assert_only_the_first_session_stays_open();
    }
}

#[test]
fn a_search_that_waits_for_a_session_says_so_and_can_be_cancelled() {
    for (tables, held, waiting) in [
        (&["one", "two"], true, "Reading the list of tables…"),
        (
            &["lost_and_held", "two"],
            false,
            "Opening a new connection… · Searched 0 of 2 tables · 0 matches",
        ),
    ] {
        let mut fixture = Fixture::new(tables);
        fixture.server.hold_sessions.store(held, Ordering::SeqCst);
        let search = fixture.start();
        until(
            &mut fixture.engine,
            |event| matches!(event, Event::DataSearch { update, .. } if update.status.text == waiting),
        );
        fixture.engine.cancel_export(search).unwrap();
        let found = wait(&mut fixture.engine);
        assert_eq!(found.status.phase, SearchPhase::Cancelled);
        fixture.assert_only_the_first_session_stays_open();
    }
}

#[test]
fn a_search_fails_when_no_new_session_opens_or_when_its_task_panics() {
    for (tables, reason) in [
        (
            &["one", "lost_for_good", "two"],
            "The server refused a session.",
        ),
        (
            &["one", "panic", "two"],
            "An internal fault stopped the search.",
        ),
    ] {
        let mut fixture = Fixture::new(tables);
        fixture.start();
        let found = wait(&mut fixture.engine);
        assert_eq!(found.status.phase, SearchPhase::Failed);
        assert_eq!(
            found.status.text,
            format!("{reason} · Searched 1 of 3 tables · 1 match")
        );
        assert_each_table_has_an_outcome(&found);
    }
}

#[test]
fn a_disconnect_ends_the_search_before_the_connection_and_only_one_time() {
    let mut fixture = Fixture::new(&["one", "slow", "two"]);
    fixture.start();
    fixture.wait_until_a_table_is_read();
    fixture.engine.disconnect(fixture.connection).unwrap();
    let found = wait(&mut fixture.engine);
    assert_eq!(found.status.phase, SearchPhase::Failed);
    assert_each_table_has_an_outcome(&found);
    until(&mut fixture.engine, |event| {
        assert!(!matches!(event, Event::DataSearch { .. }));
        matches!(event, Event::Disconnected { .. })
    });
    std::thread::sleep(Duration::from_millis(300));
    while let Some(event) = fixture.engine.try_event() {
        assert!(!matches!(event, Event::DataSearch { .. }));
    }
}

#[test]
fn a_database_switch_ends_the_search_of_the_old_database() {
    let mut fixture = Fixture::new(&["slow", "two"]);
    fixture.start();
    fixture.wait_until_a_table_is_read();
    let options = ConnectionOptions::Sqlite {
        path: "other".into(),
        read_only: false,
    };
    fixture
        .engine
        .switch_database(fixture.connection, options, 7)
        .unwrap();
    let found = wait(&mut fixture.engine);
    assert_eq!(found.status.phase, SearchPhase::Failed);
    assert_eq!(
        found.status.text,
        "The connection moved to another database. · Searched 0 of 2 tables · 0 matches"
    );
    until(&mut fixture.engine, |event| {
        matches!(event, Event::DatabaseSwitched { .. })
    });
    fixture.start();
}
