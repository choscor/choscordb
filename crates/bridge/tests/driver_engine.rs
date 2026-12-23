use choscordb_bridge::*;

#[test]
fn only_duckdb_needs_a_separate_engine() {
    let folder = tempfile::tempdir().unwrap();
    let storage = folder.path().join("choscordb.sqlite");
    let engine = new_engine_with_storage(storage.to_str().unwrap());
    assert!(!driver_engine_status(&engine, "sqlite").required);
    let status = driver_engine_status(&engine, "duckdb");
    assert!(status.required && !status.busy);
    if choscordb_driver_duckdb::EngineRelease::current().is_some() {
        assert_eq!(
            (status.failed, status.action.as_str()),
            (false, "Download engine")
        );
        assert!(status.text.contains("separate"), "{}", status.text);
        assert!(!driver_engine_cancel(&engine, "duckdb").busy);
    } else {
        assert!(status.failed && status.action.is_empty());
    }
}

#[test]
#[ignore = "downloads the DuckDB engine"]
fn the_published_engine_installs_and_opens_a_database() {
    let temporary = tempfile::tempdir().unwrap();
    let folder = std::env::var_os("CHOSCORDB_TEST_DATA_DIRECTORY")
        .map_or_else(|| temporary.path().to_path_buf(), Into::into);
    let storage = folder.join("choscordb.sqlite");
    let engine = new_engine_with_storage(storage.to_str().unwrap());
    assert!(driver_engine_download(&engine, "duckdb").busy);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    let status = loop {
        let status = driver_engine_status(&engine, "duckdb");
        if !status.busy {
            break status;
        }
        assert!(std::time::Instant::now() < deadline, "{}", status.text);
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    assert!(
        !status.failed && status.action.is_empty(),
        "{}",
        status.text
    );
    let release = choscordb_driver_duckdb::EngineRelease::current().unwrap();
    let library = folder
        .join(format!("engines/duckdb-{}", release.version))
        .join(release.library_name);
    assert!(choscordb_driver_duckdb::engine_installed(&library));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        use choscordb_driver_api::{ConnectionOptions, DatabaseDriver};
        let mut connection = choscordb_driver_duckdb::DuckDbDriver::new(Some(library))
            .connect(ConnectionOptions::Duckdb {
                path: ":memory:".into(),
                read_only: false,
            })
            .await
            .unwrap();
        connection.close().await.unwrap();
    });
}
