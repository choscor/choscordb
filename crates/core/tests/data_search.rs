use choscordb_core::{
    DataSearchRequest, Engine, EngineConfig, Event, MAX_SEARCH_TEXT_CHARS, SearchMode, SubmitError,
    data_search_machine::SearchPhase,
};
use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
use std::sync::Arc;
#[path = "support/search.rs"]
mod search;
use search::{Found, contains, hit, until};

const FIXTURE: &str = "
CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT, note TEXT, photo BLOB);
INSERT INTO people VALUES
  (1, 'Ada Lovelace', '100% sure', x'416461'),
  (2, 'Bob', 'knows ada', NULL),
  (3, 'Eve', '1000 sure', NULL);
CREATE TABLE orders(code TEXT, line INTEGER, total REAL, PRIMARY KEY(code, line)) WITHOUT ROWID;
INSERT INTO orders VALUES ('A-1', 1, 42.5), ('A-1', 2, 42);
CREATE TABLE \"odd\"\"name\"(\"rowid\" TEXT, \"select\" TEXT);
INSERT INTO \"odd\"\"name\" VALUES ('x', 'it''s Ada');
CREATE TABLE numbers(value INTEGER);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 120000)
INSERT INTO numbers SELECT i FROM n;
CREATE VIEW names AS SELECT name FROM people;
";

struct Fixture {
    engine: Engine,
    connection: ConnectionId,
    _file: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("fixture.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(FIXTURE)
            .unwrap();
        Self::open(path, folder)
    }
    fn open(path: std::path::PathBuf, folder: tempfile::TempDir) -> Self {
        let mut engine =
            Engine::new(EngineConfig::default(), vec![Arc::new(SqliteDriver)]).unwrap();
        let read_only = false;
        let options = ConnectionOptions::Sqlite { path, read_only };
        let connection = engine.connect("sqlite", options).unwrap();
        until(&mut engine, |event| {
            matches!(event, Event::Connected { .. })
        });
        Self {
            engine,
            connection,
            _file: folder,
        }
    }
    fn search(&mut self, request: DataSearchRequest) -> Found {
        search::run(&mut self.engine, self.connection, request)
    }
}

#[test]
fn a_search_finds_a_text_in_each_table_and_names_what_it_left_out() {
    let found = Fixture::new().search(contains("ada"));
    assert_eq!(
        found.matches,
        [
            hit("main.odd\"name", "select", "it's Ada", ""),
            hit("main.people", "name", "Ada Lovelace", "id = 1"),
            hit("main.people", "note", "knows ada", "id = 2"),
        ]
    );
    assert_eq!(
        found.gaps,
        [(
            "main.people".into(),
            "Binary data is not searched: photo.".into()
        )]
    );
    assert_eq!(found.status.phase, SearchPhase::Complete);
    assert_eq!(
        found.status.text,
        "Searched all 4 tables · 3 matches · 1 table searched in part · 1 view not included"
    );
}

#[test]
fn match_case_and_wildcard_characters_are_literal() {
    let mut fixture = Fixture::new();
    let exact_case = DataSearchRequest {
        match_case: true,
        ..contains("ada")
    };
    assert_eq!(
        fixture.search(exact_case).matches,
        [hit("main.people", "note", "knows ada", "id = 2")]
    );
    assert_eq!(
        fixture.search(contains("100%")).matches,
        [hit("main.people", "note", "100% sure", "id = 1")]
    );
}

#[test]
fn an_exact_search_reads_past_the_first_window_and_scope_and_views_are_respected() {
    let mut fixture = Fixture::new();
    let exact = |text: &str| DataSearchRequest {
        mode: SearchMode::Exact,
        ..contains(text)
    };
    assert_eq!(
        fixture.search(exact("119999")).matches,
        [hit("main.numbers", "value", "119999", "")]
    );
    let found = fixture.search(exact("42"));
    assert_eq!(found.matches.len(), 2);
    assert!(
        found
            .matches
            .contains(&hit("main.orders", "total", "42.0", "code = A-1, line = 2"))
    );
    let mut view = DataSearchRequest {
        include_views: true,
        ..exact("Bob")
    };
    assert_eq!(fixture.search(view.clone()).matches.len(), 2);
    view.scope.table = Some("names".into());
    let found = fixture.search(view);
    assert_eq!(found.matches, [hit("main.names", "name", "Bob", "")]);
    assert_eq!(found.status.text, "Searched 1 table · 1 match");
}

#[test]
fn a_table_with_too_many_matches_makes_the_search_incomplete() {
    let found = Fixture::new().search(contains("9"));
    assert_eq!(found.status.phase, SearchPhase::Incomplete);
    assert_eq!(found.matches.len(), 100);
    assert_eq!(
        found.status.text,
        "Not complete · Searched 3 of 4 tables · 100 matches · 1 table not finished · 1 table searched in part · 1 view not included"
    );
    assert_eq!(found.gaps.len(), 2);
}

#[test]
fn the_statement_of_a_match_opens_its_row() {
    let mut fixture = Fixture::new();
    let found = fixture.search(contains("ada"));
    let folder = fixture._file.path().join("fixture.db");
    let database = rusqlite::Connection::open(folder).unwrap();
    assert!(
        found
            .sql
            .contains(&"SELECT *\nFROM \"main\".\"people\"\nWHERE \"id\" = '2'".into())
    );
    for sql in found.sql {
        let mut statement = database.prepare(&sql).unwrap();
        assert_eq!(statement.query_map([], |_| Ok(())).unwrap().count(), 1);
    }
}

#[test]
fn a_wrong_request_and_a_second_search_are_refused() {
    let mut fixture = Fixture::new();
    for text in ["", "a\0b", &"x".repeat(MAX_SEARCH_TEXT_CHARS + 1)] {
        assert!(contains(text).check().is_err());
        assert_eq!(
            fixture
                .engine
                .start_data_search(fixture.connection, contains(text)),
            Err(SubmitError::InvalidInput)
        );
    }
    let start = |fixture: &mut Fixture| {
        fixture
            .engine
            .start_data_search(fixture.connection, contains("ada"))
    };
    start(&mut fixture).unwrap();
    assert_eq!(start(&mut fixture), Err(SubmitError::ResourceLimit));
}

#[test]
fn an_in_memory_database_reports_that_it_has_one_connection() {
    let folder = tempfile::tempdir().unwrap();
    let found = Fixture::open(":memory:".into(), folder).search(contains("ada"));
    assert_eq!(found.status.phase, SearchPhase::Failed);
    assert!(
        found.status.text.starts_with(
            "This database has only one connection, so a search cannot run beside it."
        )
    );
}
