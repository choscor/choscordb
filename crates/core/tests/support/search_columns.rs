use super::search::{self, contains};
use choscordb_core::{
    DataSearchRequest, Engine, Event, SearchMode, data_search_machine::SearchPhase,
};
use choscordb_driver_api::{ConnectionId, QueryOptions, SearchScope};

pub struct Case(pub SearchMode, pub &'static str, pub &'static str);

pub fn statement(engine: &mut Engine, connection: ConnectionId, sql: &str) {
    let query = engine
        .execute(connection, sql.into(), QueryOptions::default())
        .unwrap();
    let event = search::until(engine, |event| {
        matches!(event, Event::Schema { .. } | Event::QueryFailed { .. })
    });
    if let Event::QueryFailed { error, .. } = event {
        panic!("{sql}: {}", error.message);
    }
    engine.fetch_page_at(query, 0).unwrap();
    search::until(engine, |event| matches!(event, Event::StoredPage { .. }));
    engine.release_query(query).unwrap();
}

pub fn check(engine: &mut Engine, connection: ConnectionId, scope: SearchScope, cases: &[Case]) {
    for Case(mode, text, columns) in cases {
        let request = DataSearchRequest {
            mode: *mode,
            scope: scope.clone(),
            ..contains(text)
        };
        let found = search::run(engine, connection, request);
        assert_eq!(found.status.phase, SearchPhase::Complete, "{found:?}");
        assert_eq!(found.status.tables, 1, "{found:?}");
        let names: Vec<_> = found.matches.iter().map(|hit| hit.1.as_str()).collect();
        assert_eq!(names.join(" "), *columns, "{mode:?} {text}");
        for sql in &found.sql {
            statement(engine, connection, sql);
        }
    }
}
