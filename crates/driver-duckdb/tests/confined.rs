use choscordb_driver_api::*;
use std::time::{Duration, Instant};
#[path = "support/engine.rs"]
mod engine;
use engine::{driver, options, query};

async fn ended(mut connection: Box<dyn Connection>) {
    connection.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the DuckDB engine"]
async fn a_confined_session_reaches_only_its_own_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("shop.duckdb");
    let outside = folder.path().join("secret.csv");
    std::fs::write(&outside, "a\n1\n").unwrap();
    let mut owner = driver().connect(options(&path, false)).await.unwrap();
    query(&mut *owner, "CREATE TABLE t AS SELECT 1 AS a")
        .await
        .unwrap();
    let error = driver()
        .connect_confined(options(&path, true))
        .await
        .err()
        .expect("a confined session opened beside the open file");
    assert_eq!(error.kind, ErrorKind::Unsupported, "{}", error.message);
    assert!(error.message.contains("disconnect it"), "{}", error.message);
    ended(owner).await;

    for read_only in [true, false] {
        let mut session = driver()
            .connect_confined(options(&path, read_only))
            .await
            .unwrap();
        query(&mut *session, "SELECT * FROM t").await.unwrap();
        let outside = outside.display();
        for sql in [
            format!("SELECT * FROM read_csv('{outside}')"),
            format!("SELECT * FROM '{outside}'"),
            format!("COPY t TO '{outside}'"),
            format!("ATTACH '{outside}.db'"),
            "SET enable_external_access = true".to_owned(),
            "SET lock_configuration = false".to_owned(),
            "INSTALL httpfs".to_owned(),
        ] {
            assert!(query(&mut *session, &sql).await.is_err(), "{sql} ran");
        }
        assert_eq!(
            query(&mut *session, "INSERT INTO t VALUES (2)")
                .await
                .is_err(),
            read_only
        );
        ended(session).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the DuckDB engine"]
async fn the_person_waits_for_a_confined_session_and_then_connects() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("shop.duckdb");
    let mut first = driver().connect(options(&path, false)).await.unwrap();
    query(&mut *first, "CREATE TABLE t(a INTEGER)")
        .await
        .unwrap();
    ended(first).await;
    let session = driver()
        .connect_confined(options(&path, true))
        .await
        .unwrap();
    let started = Instant::now();
    let person = tokio::spawn(async move { driver().connect(options(&path, false)).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!person.is_finished());
    ended(session).await;
    let mut person = person.await.unwrap().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    query(&mut *person, "INSERT INTO t VALUES (1)")
        .await
        .unwrap();
}
