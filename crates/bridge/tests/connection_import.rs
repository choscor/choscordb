use choscordb_bridge::*;
use std::time::{Duration, Instant};

const DBEAVER: &str = r##"{"connections": {
  "a": {"provider": "postgresql", "driver": "postgres-jdbc", "name": "Orders", "folder": "Shop",
    "configuration": {"host": "db.example.com", "port": "5433", "database": "orders", "user": "ada",
      "password": "s3cret", "type": "prod"}},
  "b": {"provider": "mysql", "driver": "mariaDB", "name": "Known",
    "configuration": {"host": "localhost", "port": "3306", "user": "shop"}},
  "c": {"provider": "db2", "driver": "db2_luw", "name": "Main", "configuration": {"host": "big"}}
}}"##;

fn event(engine: &mut BridgeEngine) -> ffi::BridgeEvent {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = drain_events(engine).into_iter().next() {
            return event;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn rows_show_what_is_ready_saved_and_skipped() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("data-sources.json");
    std::fs::write(&file, DBEAVER).unwrap();
    let saved = ffi::ProfileDto {
        driver: "mariadb".into(),
        host: "LOCALHOST".into(),
        port: 3306,
        user: "shop".into(),
        ..Default::default()
    };
    let import = connection_import_read(file.to_str().unwrap(), vec![saved]);
    let shown = connection_import_shown(&import);
    assert_eq!(shown.error, "");
    assert!(shown.has_passwords);
    let rows: Vec<_> = shown
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.status.as_str(), row.selected))
        .collect();
    assert_eq!(
        rows,
        [
            ("Orders", "Ready.", true),
            ("Known", "Already saved.", false),
            (
                "Main",
                "Skipped. ChoscorDB cannot open db2 connections.",
                false
            )
        ]
    );
    assert_eq!(shown.rows[0].driver, "PostgreSQL");
    assert_eq!(shown.rows[0].address, "db.example.com:5433/orders");
    assert_eq!(shown.rows[1].driver, "MariaDB");
    assert!(!shown.rows[2].available);

    let mut engine = new_engine();
    assert!(!profile_import(&mut engine, &import, vec![], true, 1).accepted);
    assert!(profile_import(&mut engine, &import, vec![0], false, 2).accepted);
    let imported = event(&mut engine);
    assert_eq!(imported.kind, "profiles_imported");
    assert_eq!(
        (
            imported.imported_profiles.len(),
            imported.imported_folders.len()
        ),
        (1, 1)
    );
    assert!(profile_list(&mut engine, 3).accepted);
    let listed = event(&mut engine);
    assert_eq!(listed.profiles[0].environment, "production");
    assert_eq!(listed.profiles[0].credential_ref, "");
    assert_eq!(listed.profiles[0].group_id, imported.imported_folders[0]);
}

#[test]
fn an_unknown_file_gives_the_error() {
    let folder = tempfile::tempdir().unwrap();
    let import = connection_import_read(folder.path().to_str().unwrap(), vec![]);
    assert!(
        connection_import_shown(&import)
            .error
            .contains("no connections")
    );
}

#[test]
fn a_row_shows_the_name_of_each_database_without_sql() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("data-sources.json");
    for engine in choscordb_driver_api::NosqlEngine::ALL {
        let traits = engine.traits();
        let source = serde_json::json!({"connections": {"a": {
            "provider": traits.id, "driver": traits.id, "name": "Shop",
            "configuration": {"host": "localhost", "port": "1234"}
        }}});
        std::fs::write(&file, source.to_string()).unwrap();
        let import = connection_import_read(file.to_str().unwrap(), vec![]);
        let shown = connection_import_shown(&import);
        assert_eq!(shown.rows[0].driver, traits.label);
    }
}
