use choscordb_core::{DataSearchMatch, DataSearchRequest, DataSearchStatus, Engine, Event};
use choscordb_driver_api::ConnectionId;
use std::time::{Duration, Instant};

pub type Hit = (String, String, String, String);

#[derive(Debug, Default)]
pub struct Found {
    pub status: DataSearchStatus,
    pub matches: Vec<Hit>,
    pub sql: Vec<String>,
    pub gaps: Vec<(String, String)>,
}

pub fn until(engine: &mut Engine, wanted: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match engine.try_event() {
            Some(event) if wanted(&event) => return event,
            Some(_) => {}
            None => {
                assert!(Instant::now() < deadline, "the event did not arrive");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

pub fn contains(text: &str) -> DataSearchRequest {
    DataSearchRequest {
        text: text.into(),
        ..Default::default()
    }
}

pub fn hit(table: &str, column: &str, value: &str, row: &str) -> Hit {
    (table.into(), column.into(), value.into(), row.into())
}

pub fn wait(engine: &mut Engine) -> Found {
    let mut found = Found::default();
    loop {
        let event = until(engine, |event| matches!(event, Event::DataSearch { .. }));
        let Event::DataSearch { update, .. } = event else {
            unreachable!()
        };
        for found_match in update.matches {
            let DataSearchMatch {
                table,
                column,
                value,
                row,
                ..
            } = &found_match;
            found.matches.push(hit(table, column, value, row));
            found.sql.push(found_match.sql);
        }
        let gaps = update.gaps.into_iter();
        found.gaps.extend(gaps.map(|gap| (gap.table, gap.reason)));
        found.status = update.status;
        if found.status.phase.is_ended() {
            found.matches.sort();
            return found;
        }
    }
}

pub fn run(engine: &mut Engine, connection: ConnectionId, request: DataSearchRequest) -> Found {
    engine.start_data_search(connection, request).unwrap();
    wait(engine)
}
