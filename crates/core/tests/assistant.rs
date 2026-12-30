use choscordb_core::*;
use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
use proptest::prelude::*;
use serde_json::{Value as Json, json};
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(10);
const ENDLESS: &str =
    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c";

#[derive(Clone, Default)]
struct Spy {
    ran: Arc<Mutex<Vec<String>>>,
    cannot_lock: bool,
}

struct SpySession {
    inner: Box<dyn Connection>,
    spy: Spy,
}

#[async_trait::async_trait]
impl DatabaseDriver for Spy {
    fn id(&self) -> &'static str {
        "sqlite"
    }
    fn capabilities(&self) -> DriverCapabilities {
        SqliteDriver.capabilities()
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        Ok(Box::new(SpySession {
            inner: SqliteDriver.connect(options).await?,
            spy: self.clone(),
        }))
    }
}

#[async_trait::async_trait]
impl Connection for SpySession {
    fn read_only_session_sql(&self) -> Option<&'static str> {
        if self.spy.cannot_lock {
            None
        } else {
            self.inner.read_only_session_sql()
        }
    }
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        self.inner.cancellation_handle()
    }
    async fn execute_bounded(
        &mut self,
        sql: &str,
        options: QueryOptions,
        bytes: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        self.spy.ran.lock().unwrap().push(sql.to_owned());
        self.inner.execute_bounded(sql, options, bytes).await
    }
    async fn load_metadata(&mut self, parent: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        self.inner.load_metadata(parent).await
    }
    async fn commit(&mut self) -> Result<()> {
        self.inner.commit().await
    }
    async fn rollback(&mut self) -> Result<()> {
        self.inner.rollback().await
    }
    async fn close(&mut self) -> Result<()> {
        self.inner.close().await
    }
}

struct App {
    folder: tempfile::TempDir,
    engine: Engine,
    spy: Spy,
    events: Vec<Event>,
    token: u64,
}

impl App {
    fn new(cannot_lock: bool) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let spy = Spy {
            cannot_lock,
            ..Default::default()
        };
        let engine = Engine::new(
            EngineConfig {
                storage_path: Some(folder.path().join("choscordb.sqlite")),
                ..Default::default()
            },
            vec![Arc::new(spy.clone())],
        )
        .unwrap();
        rusqlite::Connection::open(folder.path().join("shop.sqlite"))
            .unwrap()
            .execute_batch("CREATE TABLE t(a INTEGER, note TEXT); INSERT INTO t VALUES (1, 'one')")
            .unwrap();
        Self {
            folder,
            engine,
            spy,
            events: Vec::new(),
            token: 0,
        }
    }

    fn until<T>(&mut self, mut seen: impl FnMut(&Event) -> Option<T>) -> T {
        let deadline = Instant::now() + LIMIT;
        let mut position = 0;
        loop {
            while let Some(event) = self.engine.try_event() {
                self.events.push(event);
            }
            while position < self.events.len() {
                if let Some(found) = seen(&self.events[position]) {
                    self.events.drain(..=position);
                    return found;
                }
                position += 1;
            }
            assert!(Instant::now() < deadline, "the event did not arrive");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn enable(&mut self, enabled: bool) {
        self.token += 1;
        let token = self.token;
        self.engine
            .assistant_preferences_set(AssistantPreferences { enabled }, token)
            .unwrap();
        self.until(|event| {
            matches!(event, Event::Assistant(AssistantNotice::Preferences { request_token, .. }) if *request_token == token)
                .then_some(())
        });
    }

    fn share(&mut self, access: AssistantAccess, safety: SafetyLevel) {
        self.token += 1;
        let token = self.token;
        let path = self.folder.path().join("shop.sqlite");
        let profile = ConnectionProfile {
            id: "shop".into(),
            name: "Shop".into(),
            group_id: None,
            configuration: ProfileConfiguration::Sqlite {
                path: path.to_str().unwrap().into(),
                read_only: false,
            },
            credential_ref: None,
            proxy_credential_ref: None,
            ssh_jump_credential_refs: Default::default(),
            ssh_jump_private_key_refs: Default::default(),
            environment: ConnectionEnvironment::Production,
            environment_label: None,
            color: Default::default(),
            safety,
            tls_credential_ref: None,
            ssh_credential_ref: None,
            ssh_private_key_ref: None,
            row_limit: 0,
            assistant: access,
        };
        self.engine.profile_save(profile, token).unwrap();
        self.until(|event| {
            matches!(event, Event::ProfileSaved { request_token, .. } if *request_token == token)
                .then_some(())
        });
    }

    fn question(&mut self) -> AssistantQuestion {
        self.until(|event| match event {
            Event::Assistant(AssistantNotice::Asked(question)) => Some(question.clone()),
            _ => None,
        })
    }

    fn closed(&mut self, id: u64) {
        self.until(|event| {
            matches!(event, Event::Assistant(AssistantNotice::Closed(question)) if *question == id)
                .then_some(())
        });
    }

    fn rows(&self) -> i64 {
        rusqlite::Connection::open(self.folder.path().join("shop.sqlite"))
            .unwrap()
            .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
            .unwrap()
    }

    fn assistant(&self) -> Assistant {
        let file = self.folder.path().join(ASSISTANT_ENDPOINT_FILE);
        let deadline = Instant::now() + LIMIT;
        while !file.exists() {
            assert!(Instant::now() < deadline, "the app did not start listening");
            std::thread::sleep(Duration::from_millis(1));
        }
        Assistant::new(&file)
    }
}

struct Assistant {
    input: PipeWriter,
    output: BufReader<PipeReader>,
    id: u64,
}

impl Assistant {
    fn new(file: &Path) -> Self {
        let (near, input) = std::io::pipe().unwrap();
        let (output, far) = std::io::pipe().unwrap();
        let file = file.to_owned();
        std::thread::spawn(move || choscordb_assistant::relay(&file, near, far));
        Self {
            input,
            output: BufReader::new(output),
            id: 0,
        }
    }

    fn send(&mut self, tool: &str, arguments: Json) -> u64 {
        self.id += 1;
        let request = json!({"jsonrpc": "2.0", "id": self.id, "method": "tools/call", "params": {
            "name": tool,
            "arguments": arguments,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        }});
        writeln!(self.input, "{request}").unwrap();
        self.id
    }

    fn sql(&mut self, tool: &str, sql: &str) -> u64 {
        self.send(tool, json!({"connection": "shop", "sql": sql}))
    }

    fn cancel(&mut self, id: u64) {
        let note = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": id}});
        writeln!(self.input, "{note}").unwrap();
    }

    fn answer(&mut self) -> std::result::Result<Json, String> {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let answer: Json = serde_json::from_str(&line).unwrap();
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        if answer["result"]["isError"] == json!(false) {
            Ok(serde_json::from_str(text).unwrap())
        } else {
            Err(text.to_owned())
        }
    }

    fn call(&mut self, tool: &str, arguments: Json) -> std::result::Result<Json, String> {
        self.send(tool, arguments);
        self.answer()
    }

    fn run(&mut self, tool: &str, sql: &str) -> std::result::Result<Json, String> {
        self.sql(tool, sql);
        self.answer()
    }
}

#[test]
fn nothing_is_shared_until_the_person_turns_it_on() {
    let mut app = App::new(false);
    app.share(AssistantAccess::ReadOnly, SafetyLevel::ConfirmWrites);
    let file = app.folder.path().join(ASSISTANT_ENDPOINT_FILE);
    assert!(!file.exists());
    app.enable(true);
    let mut assistant = app.assistant();
    app.share(AssistantAccess::Off, SafetyLevel::Silent);
    let listed = assistant.call("list_connections", json!({})).unwrap();
    assert_eq!(listed["connections"], json!([]));
    let hidden = assistant.run("run_query", "SELECT 1").unwrap_err();
    let unknown = assistant
        .call(
            "run_query",
            json!({"connection": "other", "sql": "SELECT 1"}),
        )
        .unwrap_err();
    assert_eq!(hidden, unknown);
    assert!(app.spy.ran.lock().unwrap().is_empty());
    app.enable(false);
    let deadline = Instant::now() + LIMIT;
    while file.exists() {
        assert!(Instant::now() < deadline, "the app still listens");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_shared_connection_shows_its_data_and_not_its_settings() {
    let mut app = App::new(false);
    app.share(AssistantAccess::ReadOnly, SafetyLevel::Silent);
    app.enable(true);
    let mut assistant = app.assistant();
    let listed = assistant.call("list_connections", json!({})).unwrap();
    assert_eq!(
        listed["connections"],
        json!([{"id": "shop", "name": "Shop", "database_type": "sqlite",
            "environment": "Production", "reads": "allowed", "changes": "not allowed"}])
    );
    let answer = assistant.run("run_query", "SELECT a, note FROM t").unwrap();
    assert_eq!(answer["rows"], json!([[1, "one"]]));
    assert_eq!(answer["columns"][0]["name"], "a");
    assert_eq!(answer["more_rows"], false);

    let mut parent = Json::Null;
    let mut names = Vec::new();
    for _ in 0..4 {
        let mut call = json!({"connection": "shop"});
        if !parent.is_null() {
            call["parent"] = parent.clone();
        }
        let page = assistant.call("list_objects", call).unwrap();
        let objects = page["objects"].as_array().unwrap().clone();
        names.extend(objects.iter().map(|object| object["name"].clone()));
        let Some(next) = objects.iter().find(|object| object["id"].is_string()) else {
            break;
        };
        parent = next["id"].clone();
    }
    assert!(names.contains(&json!("t")), "{names:?}");
    assert!(names.contains(&json!("note")), "{names:?}");
    let forged = format!("{}{}", "0".repeat(32), &parent.as_str().unwrap()[32..]);
    for parent in ["main".to_owned(), forged] {
        let error = assistant
            .call(
                "list_objects",
                json!({"connection": "shop", "parent": parent}),
            )
            .unwrap_err();
        assert!(error.contains("not an id"), "{error}");
    }
}

#[test]
fn large_answers_are_cut_and_say_so() {
    let mut app = App::new(false);
    app.share(AssistantAccess::ReadOnly, SafetyLevel::Silent);
    app.enable(true);
    let mut assistant = app.assistant();
    let series = |limit: u32| {
        format!("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < {limit})")
    };
    let sql = format!("{} SELECT x FROM c", series(500));
    let answer = assistant.run("run_query", &sql).unwrap();
    assert_eq!(answer["row_count"], 100);
    assert_eq!(answer["more_rows"], true);
    let sql = format!("{} SELECT x, printf('%.5000c', 'é') FROM c", series(100));
    let answer = assistant.run("run_query", &sql).unwrap();
    assert!(answer.to_string().len() < 300 * 1024);
    assert_eq!(answer["more_rows"], true);
    let cell = answer["rows"][0][1].as_str().unwrap();
    assert!(cell.contains("bytes in total"), "{cell}");
}

#[test]
fn reads_never_change_data_and_changes_need_a_yes() {
    let mut app = App::new(false);
    app.share(AssistantAccess::ReadOnly, SafetyLevel::Silent);
    app.enable(true);
    let mut assistant = app.assistant();
    let insert = "INSERT INTO t VALUES (2, 'two')";
    for (tool, sql) in [
        ("run_query", insert),
        ("run_change", insert),
        ("run_query", "SELECT 1; DROP TABLE t"),
        ("run_change", "COMMIT; DROP TABLE t"),
        ("run_change", "BEGIN"),
        ("run_query", ""),
    ] {
        assert!(assistant.run(tool, sql).is_err(), "{sql} ran");
    }
    app.share(AssistantAccess::AskBeforeChanges, SafetyLevel::ReadOnly);
    assert!(assistant.run("run_change", insert).is_err());
    assert_eq!(app.rows(), 1);

    app.share(AssistantAccess::AskBeforeChanges, SafetyLevel::Silent);
    assistant.sql("run_change", insert);
    let question = app.question();
    assert_eq!(question.sql, insert);
    assert!(question.title.contains("Shop"));
    assert!(question.reason.contains("Production"));
    assert!(
        app.engine
            .assistant_answer(question.question + 1, true)
            .is_err()
    );
    app.engine
        .assistant_answer(question.question, false)
        .unwrap();
    assert!(
        app.engine
            .assistant_answer(question.question, true)
            .is_err()
    );
    assert!(assistant.answer().unwrap_err().contains("did not approve"));
    app.closed(question.question);
    assert_eq!(app.rows(), 1);

    assistant.sql("run_change", insert);
    let second = app.question();
    assert_ne!(second.question, question.question);
    assert!(
        app.engine
            .assistant_answer(question.question, true)
            .is_err()
    );
    app.engine.assistant_answer(second.question, true).unwrap();
    assert_eq!(assistant.answer().unwrap()["affected_rows"], 1);
    assert_eq!(app.rows(), 2);

    app.engine.history_list(10, 0, 900).unwrap();
    let entries = app.until(|event| match event {
        Event::HistoryListed { entries, .. } => Some(entries.clone()),
        _ => None,
    });
    assert_eq!(entries.len(), 1);
    assert!(entries[0].assistant);
    assert_eq!(entries[0].sql, insert);
}

#[test]
fn connections_that_ask_for_everything_also_ask_for_reads() {
    let mut app = App::new(false);
    app.share(AssistantAccess::ReadOnly, SafetyLevel::ConfirmAll);
    app.enable(true);
    let mut assistant = app.assistant();
    assistant.sql("run_query", "SELECT a FROM t");
    let question = app.question();
    assert!(app.spy.ran.lock().unwrap().is_empty());
    app.engine
        .assistant_answer(question.question, true)
        .unwrap();
    assert_eq!(assistant.answer().unwrap()["rows"], json!([[1]]));
}

#[test]
fn a_server_that_cannot_lock_reads_asks_or_refuses() {
    let mut app = App::new(true);
    app.share(AssistantAccess::ReadOnly, SafetyLevel::Silent);
    app.enable(true);
    let mut assistant = app.assistant();
    assert!(assistant.run("run_query", "SELECT a FROM t").is_err());
    assert!(app.spy.ran.lock().unwrap().is_empty());
    app.share(AssistantAccess::AskBeforeChanges, SafetyLevel::Silent);
    assistant.sql("run_query", "SELECT a FROM t");
    let question = app.question();
    assert!(question.reason.contains("cannot block changes"));
    app.engine
        .assistant_answer(question.question, true)
        .unwrap();
    assert_eq!(assistant.answer().unwrap()["row_count"], 1);
}

#[test]
fn taking_access_away_closes_the_question_and_stops_the_statement() {
    let mut app = App::new(false);
    app.share(AssistantAccess::AskBeforeChanges, SafetyLevel::Silent);
    app.enable(true);
    let mut assistant = app.assistant();
    assistant.sql("run_change", "DELETE FROM t");
    let question = app.question();
    app.share(AssistantAccess::ReadOnly, SafetyLevel::Silent);
    app.closed(question.question);
    assert!(
        app.engine
            .assistant_answer(question.question, true)
            .is_err()
    );
    assert!(assistant.answer().unwrap_err().contains("did not run"));
    assert_eq!(app.rows(), 1);

    let running = |app: &App| {
        let deadline = Instant::now() + LIMIT;
        while app.spy.ran.lock().unwrap().last().map(String::as_str) != Some(ENDLESS) {
            assert!(Instant::now() < deadline, "the statement did not start");
            std::thread::sleep(Duration::from_millis(1));
        }
        app.spy.ran.lock().unwrap().clear();
    };
    assistant.sql("run_query", ENDLESS);
    running(&app);
    let started = Instant::now();
    app.share(AssistantAccess::Off, SafetyLevel::Silent);
    assert!(assistant.answer().unwrap_err().contains("was stopped"));
    assert!(started.elapsed() < Duration::from_secs(3));

    app.share(AssistantAccess::ReadOnly, SafetyLevel::Silent);
    let id = assistant.sql("run_query", ENDLESS);
    running(&app);
    assistant.cancel(id);
    assert_eq!(
        assistant.run("run_query", "SELECT 7").unwrap()["rows"],
        json!([[7]])
    );
}

#[derive(Clone, Debug)]
enum Act {
    Enable(bool),
    Share(AssistantAccess, SafetyLevel),
    Send,
    Answer { approve: bool, back: u64 },
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        1 => any::<bool>().prop_map(Act::Enable),
        2 => (prop::sample::select(&AssistantAccess::ALL[..]), prop::sample::select(&SafetyLevel::ALL[..]))
            .prop_map(|(access, safety)| Act::Share(access, safety)),
        4 => Just(Act::Send),
        5 => (any::<bool>(), 0..3u64).prop_map(|(approve, back)| Act::Answer { approve, back }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, max_shrink_iters: 40, ..Default::default() })]
    #[test]
    fn only_a_statement_with_its_own_yes_can_change_data(acts in prop::collection::vec(act(), 1..25)) {
        let mut app = App::new(false);
        app.share(AssistantAccess::AskBeforeChanges, SafetyLevel::ConfirmWrites);
        app.enable(true);
        let mut assistant = app.assistant();
        let (mut enabled, mut allowed) = (true, true);
        let (mut sent, mut approved) = (0, Vec::new());
        let mut shown = std::collections::BTreeMap::new();
        for act in acts {
            match act {
                Act::Enable(on) => {
                    app.enable(on);
                    if on && !enabled {
                        assistant = app.assistant();
                    }
                    enabled = on;
                }
                Act::Share(access, safety) => {
                    app.share(access, safety);
                    allowed = access == AssistantAccess::AskBeforeChanges
                        && safety != SafetyLevel::ReadOnly;
                }
                Act::Send if enabled && sent < 6 => {
                    sent += 1;
                    assistant.sql("run_change", &format!("INSERT INTO t VALUES ({sent}, 'sent')"));
                }
                Act::Send => {}
                Act::Answer { approve, back } => {
                    std::thread::sleep(Duration::from_millis(15));
                    while let Some(event) = app.engine.try_event() {
                        if let Event::Assistant(AssistantNotice::Asked(question)) = event {
                            shown.insert(question.question, question.sql);
                        }
                    }
                    let Some(last) = shown.keys().last().copied() else { continue };
                    let id = last.saturating_sub(back);
                    if app.engine.assistant_answer(id, approve).is_ok() && approve && enabled && allowed {
                        approved.push(shown[&id].clone());
                    }
                }
            }
        }
        app.enable(false);
        std::thread::sleep(Duration::from_millis(30));
        let ran: Vec<_> = app.spy.ran.lock().unwrap().iter()
            .filter(|sql| sql.starts_with("INSERT")).cloned().collect();
        for sql in &ran {
            prop_assert!(approved.contains(sql), "{} ran without its yes", sql);
            prop_assert_eq!(ran.iter().filter(|other| *other == sql).count(), 1);
        }
    }
}
