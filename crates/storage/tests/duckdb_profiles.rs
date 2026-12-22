use choscordb_storage::{ConnectionProfile, ProfileConfiguration, Storage};

fn profile(path: &str) -> ConnectionProfile {
    serde_json::from_value(
        serde_json::json!({"id":"duck", "name":"Sales", "group_id":null, "credential_ref":null,
        "configuration":{"driver":"duckdb", "path":path, "read_only":true}}),
    )
    .unwrap()
}

#[test]
fn a_duckdb_profile_round_trips_and_raises_the_schema_version() {
    let folder = tempfile::tempdir().unwrap();
    let store = folder.path().join("profiles.db");
    let saved = profile("/data/sales.duckdb");
    Storage::open(&store).unwrap().save_profile(&saved).unwrap();
    let loaded = Storage::open(&store)
        .unwrap()
        .profile("duck")
        .unwrap()
        .unwrap();
    assert_eq!(loaded, saved);
    assert_eq!(loaded.configuration.driver_id(), "duckdb");
    assert!(matches!(
        loaded.configuration,
        ProfileConfiguration::Duckdb {
            read_only: true,
            ..
        }
    ));
    let version: i64 = rusqlite::Connection::open(&store)
        .unwrap()
        .query_row("SELECT max(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(version, 7);
}

#[test]
fn a_duckdb_profile_needs_a_usable_path() {
    let mut storage = Storage::in_memory().unwrap();
    assert!(storage.save_profile(&profile("a\0b")).is_err());
}
