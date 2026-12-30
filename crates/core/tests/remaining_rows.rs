use choscordb_core::*;
use choscordb_driver_api::*;
use choscordb_driver_sqlite::SqliteDriver;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const ROWS: u64 = 2300;

struct Session {
    engine: Engine,
    connection: ConnectionId,
}

impl Session {
    fn open() -> Self {
        let mut engine =
            Engine::new(EngineConfig::default(), vec![Arc::new(SqliteDriver)]).unwrap();
        let connection = engine
            .connect(
                "sqlite",
                ConnectionOptions::Sqlite {
                    path: ":memory:".into(),
                    read_only: false,
                },
            )
            .unwrap();
        Self { engine, connection }
    }
    fn wait<T>(&mut self, mut pick: impl FnMut(Event) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(found) = self.engine.try_event().and_then(&mut pick) {
                return found;
            }
            assert!(Instant::now() < deadline, "no expected event");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn page(&mut self, query: QueryId, index: u64) -> (usize, bool) {
        self.engine.fetch_page_at(query, index).unwrap();
        self.wait(|event| match event {
            Event::StoredPage { query: q, page, .. } if q == query => {
                Some((page.rows.len(), page.has_more))
            }
            Event::QueryFailed { error, .. } => panic!("{}", error.message),
            _ => None,
        })
    }
    fn first_page(&mut self, sql: &str) -> QueryId {
        let query = self
            .engine
            .execute(self.connection, sql.into(), QueryOptions::default())
            .unwrap();
        self.wait(|event| match event {
            Event::Schema { query: q, .. } if q == query => Some(()),
            _ => None,
        });
        assert!(self.page(query, 0).1);
        query
    }
    fn end(&mut self, query: QueryId) -> std::result::Result<(), DriverError> {
        self.wait(|event| match event {
            Event::QueryFinished { query: q, .. } if q == query => Some(Ok(())),
            Event::QueryFailed { query: q, error } if q == query => Some(Err(error)),
            _ => None,
        })
    }
}

fn numbers(limit: &str) -> String {
    format!(
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n {limit}) SELECT x FROM n"
    )
}

#[test]
fn the_rest_of_a_result_is_read_and_each_page_stays_readable() {
    let mut session = Session::open();
    let query = session.first_page(&numbers(&format!("WHERE x < {ROWS}")));
    session.engine.read_remaining_rows(query).unwrap();
    session.end(query).unwrap();
    assert_eq!(session.page(query, 1), (1000, true));
    assert_eq!(session.page(query, 2), (300, false));
}

#[test]
fn a_cancel_ends_the_read_of_an_endless_result() {
    let mut session = Session::open();
    let query = session.first_page(&numbers(""));
    session.engine.read_remaining_rows(query).unwrap();
    session.engine.cancel(query).unwrap();
    let error = session.end(query).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert_eq!(error.message, "Query cancelled");
}

#[test]
fn a_statement_that_fails_after_its_first_page_reports_the_error() {
    let mut session = Session::open();
    let query = session.first_page(
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 2300) \
         SELECT CASE WHEN x = 1500 THEN json('{') ELSE x END FROM n",
    );
    session.engine.read_remaining_rows(query).unwrap();
    assert!(session.end(query).is_err());
}

#[test]
fn a_result_that_another_statement_replaced_has_no_rest_to_read() {
    let mut session = Session::open();
    let first = session.first_page(&numbers(&format!("WHERE x < {ROWS}")));
    let second = session.first_page(&numbers(&format!("WHERE x < {ROWS}")));
    session.engine.read_remaining_rows(first).unwrap();
    assert_eq!(session.end(first).unwrap_err().kind, ErrorKind::StaleHandle);
    session.engine.read_remaining_rows(second).unwrap();
    session.end(second).unwrap();
}
