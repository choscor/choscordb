use super::*;
use crate::fake::FakeServer;
use choscordb_driver_api::Value;
use std::{collections::BTreeSet, sync::atomic::Ordering};

const IDS: i64 = 4;
const SMALL: usize = 1024;
const WHOLE: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
enum Change {
    Nothing,
    Insert(i64),
    Delete(i64),
    Fail,
}

struct Walk {
    observed: BTreeSet<String>,
}

fn changes() -> Vec<Change> {
    let mut all = vec![Change::Nothing, Change::Fail];
    for id in 1..=IDS {
        all.extend([Change::Insert(id), Change::Delete(id)]);
    }
    all
}

fn text(id: i64) -> String {
    let size = if id % 2 == 0 { 700 } else { 100 };
    "x".repeat(size)
}

fn ids(page: &ResultPage) -> Vec<i64> {
    page.rows
        .iter()
        .map(|row| match row.first() {
            Some(Value::Integer(id)) => *id,
            other => panic!("unexpected key {other:?}"),
        })
        .collect()
}

impl Walk {
    fn see(&mut self, phase: &str, event: &str, next: &str) {
        self.observed
            .insert(serde_json::json!([phase, event, next]).to_string());
    }

    async fn page(
        &mut self,
        cursor: &mut ObjectCursor<FakeServer>,
        rows: usize,
        bytes: usize,
    ) -> Vec<i64> {
        let ended = cursor.next.is_none();
        let page = cursor.read(PageLimit { rows, bytes }).await;
        let next = if cursor.next.is_none() { "End" } else { "Open" };
        let Ok(page) = page else {
            self.see("Open", "Fail", next);
            return Vec::new();
        };
        assert_eq!(page.has_more, next == "Open");
        match (ended, next) {
            (true, _) => self.see("End", "Read", next),
            (false, "End") => self.see("Open", "Last", next),
            _ if page.rows.len() < rows => self.see("Open", "Cut", next),
            _ => self.see("Open", "More", next),
        }
        ids(&page)
    }

    async fn scenario(
        &mut self,
        stored: u32,
        rows: usize,
        bytes: usize,
        at: usize,
        change: Change,
    ) {
        let server = Arc::new(FakeServer::default());
        let mut stable: BTreeSet<i64> = (1..=IDS).filter(|id| stored >> id & 1 == 1).collect();
        *server.rows.lock().unwrap() = stable.iter().map(|id| (*id, text(*id))).collect();
        let session = Session::on_demand(server.clone());
        let mut cursor = ObjectCursor::open(session, DatasetRef::new("d", "rows"), WHOLE)
            .await
            .unwrap();
        let mut shown = Vec::new();
        for step in 0.. {
            assert!(step < 20, "the list does not end");
            if step == at {
                match change {
                    Change::Nothing => {}
                    Change::Insert(id) => {
                        server.rows.lock().unwrap().insert(id, text(id));
                    }
                    Change::Delete(id) => {
                        server.rows.lock().unwrap().remove(&id);
                        stable.remove(&id);
                    }
                    Change::Fail => server.fails.store(true, Ordering::SeqCst),
                }
            }
            shown.extend(self.page(&mut cursor, rows, bytes).await);
            if cursor.next.is_none() {
                break;
            }
        }
        assert_eq!(self.page(&mut cursor, rows, bytes).await, Vec::<i64>::new());
        let case = format!("{stored:b} {rows} {bytes} {at} {change:?}");
        assert!(shown.windows(2).all(|pair| pair[0] < pair[1]), "{case}");
        let missing: Vec<_> = stable.iter().filter(|id| !shown.contains(id)).collect();
        assert!(missing.is_empty(), "{case}: {missing:?}");
    }
}

#[tokio::test]
async fn every_page_order_shows_each_row_once_and_follows_the_spec_table() {
    let mut walk = Walk {
        observed: BTreeSet::new(),
    };
    for stored in (2..1u32 << (IDS + 1)).step_by(2) {
        for rows in 1..=3 {
            for bytes in [SMALL, WHOLE] {
                for at in 0..3 {
                    for change in changes() {
                        walk.scenario(stored, rows, bytes, at, change).await;
                    }
                }
            }
        }
    }
    let table: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../specs/store_paging/transitions.json"
    ))
    .unwrap();
    let expected: BTreeSet<String> = table["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(walk.observed, expected);
}

#[tokio::test]
async fn a_field_that_appears_after_the_open_is_an_error_and_not_a_silent_loss() {
    let server = Arc::new(FakeServer::default());
    let session = Session::on_demand(server.clone());
    let mut cursor = ObjectCursor::open(session, DatasetRef::new("d", "rows"), WHOLE)
        .await
        .unwrap();
    server.rows.lock().unwrap().insert(1, text(1));
    let limit = PageLimit {
        rows: 1,
        bytes: WHOLE,
    };
    let error = cursor.read(limit).await.unwrap_err();
    assert_eq!(error.kind, choscordb_driver_api::ErrorKind::StaleHandle);
}

#[tokio::test]
async fn a_finished_result_leaves_room_for_the_results_of_other_connections() {
    let server = Arc::new(FakeServer::default());
    server.rows.lock().unwrap().insert(1, text(1));
    let session = Session::on_demand(server);
    let mut cursor = ObjectCursor::open(session, DatasetRef::new("d", "rows"), WHOLE)
        .await
        .unwrap();
    let page = cursor
        .fetch_page_bounded(PageSize::default(), WHOLE)
        .await
        .unwrap();
    assert!(!page.has_more);
    assert!(cursor.retained_bytes_after_completion() < 128 * 1024);
}
