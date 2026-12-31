use super::*;
use crate::{Server, fake::FakeServer};
use choscordb_driver_api::NosqlEngine;
use std::sync::{Arc, atomic::Ordering};

fn server(rows: &[i64]) -> Arc<FakeServer> {
    let server = FakeServer::default();
    let rows = rows.iter().map(|id| (*id, format!("row {id}")));
    server.rows.lock().unwrap().extend(rows);
    Arc::new(server)
}

#[tokio::test]
async fn each_step_of_a_script_gives_the_next_store_the_same_records() {
    let source = server(&[1, 2, 3, 4, 5]);
    let target = server(&[]);
    let mut from = source.connect().await.unwrap();
    let mut into = target.connect().await.unwrap();
    let script = script(from.contents(None).await.unwrap()).unwrap();
    assert_eq!(script.left_out, ["other"]);
    let [object, index] = &script.objects[..] else {
        panic!("the records and the index are two objects")
    };
    assert!(index.after_rows && index.drop.is_none());
    let taken = object.taken.as_deref().unwrap();
    assert_eq!(perform(&mut into, taken).await.unwrap(), None);
    for step in &object.create {
        perform(&mut into, step).await.unwrap();
    }
    assert!(perform(&mut into, taken).await.unwrap().is_some());
    let rows = object.rows.as_ref().unwrap();
    let mut after = None;
    let mut pages = Vec::new();
    loop {
        let chunk = read(&mut from, &rows.source, after).await.unwrap();
        perform(&mut into, &chunk.step).await.unwrap();
        pages.push(chunk.records);
        after = chunk.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(pages, [2, 2, 1]);
    assert_eq!(*source.rows.lock().unwrap(), *target.rows.lock().unwrap());
    let count = perform(&mut into, rows.count.as_deref().unwrap()).await;
    assert_eq!(count.unwrap().as_deref(), Some("5"));
    perform(&mut into, &index.create[0]).await.unwrap();
    perform(&mut into, object.drop.as_deref().unwrap())
        .await
        .unwrap();
    assert_eq!(
        into.statements,
        ["create rows", "indexed rows", "remove rows"]
    );
}

#[tokio::test]
async fn a_create_without_an_answer_in_time_has_an_unknown_outcome() {
    let server = server(&[]);
    server.late.store(true, Ordering::SeqCst);
    let mut store = server.connect().await.unwrap();
    let script = script(store.contents(None).await.unwrap()).unwrap();
    let error = perform(&mut store, &script.objects[0].create[0])
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::OutcomeUnknown);
}

#[tokio::test]
async fn a_step_that_is_not_from_choscordb_is_refused() {
    let mut store = server(&[]).connect().await.unwrap();
    for step in ["", "DROP TABLE rows", "{\"drop\":\"rows\"}"] {
        let error = perform(&mut store, step).await.unwrap_err();
        assert_eq!(error.message, damaged().message);
        assert_eq!(
            read(&mut store, step, None).await.err().unwrap().message,
            damaged().message
        );
    }
    assert!(store.statements.is_empty());
}

#[test]
fn only_the_same_form_of_storage_shares_a_format() {
    for engine in NosqlEngine::ALL {
        assert_eq!(engine.format().format(), engine.format());
    }
}
