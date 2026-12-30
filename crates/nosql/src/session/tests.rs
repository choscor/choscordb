use super::*;
use crate::fake::{FakeServer, FakeStore};
use choscordb_driver_api::ErrorKind;
use std::sync::atomic::Ordering;

const LIMIT: Duration = Duration::from_secs(1);

fn server(answers_stop: bool) -> Arc<FakeServer> {
    let server = FakeServer::default();
    server.stops.store(answers_stop, Ordering::SeqCst);
    Arc::new(server)
}

async fn own(server: &Arc<FakeServer>) -> Arc<Session<FakeServer>> {
    let store = server.connect().await.unwrap();
    Session::opened(server.clone(), store)
}

fn hang() -> Job<FakeStore, ()> {
    Box::new(|_| Box::pin(std::future::pending()))
}

fn done() -> Job<FakeStore, u32> {
    Box::new(|_| Box::pin(async { Ok(7) }))
}

fn lose() -> Job<FakeStore, ()> {
    Box::new(|store| {
        Box::pin(async move {
            store.lost = true;
            Err(lost("MongoDB"))
        })
    })
}

#[tokio::test(start_paused = true)]
async fn a_timeout_ends_the_run_and_the_session_stays_usable() {
    let session = own(&server(true)).await;
    let error = session
        .call(Guard::within(LIMIT), hang())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert_eq!(session.call(Guard::within(LIMIT), done()).await.unwrap(), 7);
}

#[tokio::test(start_paused = true)]
async fn a_cancel_before_the_end_wins_over_a_finished_run() {
    let session = own(&server(true)).await;
    let cancel = CancelSignal::new();
    cancel.request();
    let error = session
        .call(Guard::cancelled_by(cancel), done())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
}

#[tokio::test(start_paused = true)]
async fn an_unconfirmed_stop_says_so_and_ends_the_own_session() {
    let session = own(&server(false)).await;
    let error = session
        .call(Guard::within(LIMIT), hang())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert!(error.message.contains("can still run there"));
    let error = session
        .call(Guard::within(LIMIT), done())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Disconnected);
    assert!(session.ensure_open().await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_lost_own_session_never_opens_again_by_itself() {
    let server = server(true);
    let session = own(&server).await;
    assert!(session.call(Guard::within(LIMIT), lose()).await.is_err());
    let error = session
        .call(Guard::within(LIMIT), done())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Disconnected);
    assert_eq!(server.connects.load(Ordering::SeqCst), 1);
    session.close().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_on_demand_session_connects_again_after_a_loss_or_a_failure() {
    let server = server(false);
    let session = Session::on_demand(server.clone());
    server.refuses.store(true, Ordering::SeqCst);
    assert!(session.call(Guard::within(LIMIT), done()).await.is_err());
    server.refuses.store(false, Ordering::SeqCst);
    assert_eq!(session.call(Guard::within(LIMIT), done()).await.unwrap(), 7);
    assert!(session.call(Guard::within(LIMIT), lose()).await.is_err());
    assert_eq!(session.call(Guard::within(LIMIT), done()).await.unwrap(), 7);
    assert!(session.call(Guard::within(LIMIT), hang()).await.is_err());
    assert_eq!(session.call(Guard::within(LIMIT), done()).await.unwrap(), 7);
    assert_eq!(server.connects.load(Ordering::SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn a_timeout_while_it_connects_leaves_nothing_to_stop() {
    let server = server(false);
    server.hangs.store(true, Ordering::SeqCst);
    let session = Session::on_demand(server.clone());
    let error = session
        .call(Guard::within(LIMIT), done())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert!(!error.message.contains("can still run there"));
    server.hangs.store(false, Ordering::SeqCst);
    assert_eq!(session.call(Guard::within(LIMIT), done()).await.unwrap(), 7);
}

#[tokio::test(start_paused = true)]
async fn close_stops_the_open_run_and_refuses_later_runs() {
    let session = own(&server(true)).await;
    let guard = Guard::cancelled_by(CancelSignal::new());
    let outcome = session.start(guard, hang()).await.unwrap();
    session.close().await.unwrap();
    session.close().await.unwrap();
    let error = outcome.await.unwrap().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    let error = session
        .call(Guard::within(LIMIT), done())
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Disconnected);
}

#[tokio::test(start_paused = true)]
async fn an_abandoned_call_stops_its_own_run() {
    let session = own(&server(true)).await;
    let call = session.call(Guard::cancelled_by(CancelSignal::new()), hang());
    assert!(tokio::time::timeout(LIMIT, call).await.is_err());
    assert_eq!(session.call(Guard::within(LIMIT), done()).await.unwrap(), 7);
}

#[tokio::test(start_paused = true)]
async fn close_also_ends_a_run_that_waits_for_the_session() {
    let session = own(&server(true)).await;
    let first = session
        .start(Guard::cancelled_by(CancelSignal::new()), hang())
        .await
        .unwrap();
    let waiting = session.clone();
    let second = tokio::spawn(async move {
        waiting
            .call(Guard::cancelled_by(CancelSignal::new()), hang())
            .await
    });
    tokio::task::yield_now().await;
    tokio::time::timeout(LIMIT, session.close())
        .await
        .unwrap()
        .unwrap();
    assert!(first.await.unwrap().is_err());
    assert!(second.await.unwrap().is_err());
}
