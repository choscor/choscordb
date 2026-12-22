use choscordb_storage::{ConnectionProfile, ProfileConfiguration, Storage, TlsMode};

fn profile() -> ConnectionProfile {
    serde_json::from_value(
        serde_json::json!({"id":"ch", "name":"Events", "group_id":null, "credential_ref":null,
        "configuration":{"driver":"clickhouse", "host":"db.example", "port":8443,
        "database":"events", "user":"reader", "tls":{"mode":"VerifyCa",
        "root_certificate_path":"/ca.pem", "client_identity_path":"/client.pem",
        "client_key_path":"/client.key"}}}),
    )
    .unwrap()
}

#[test]
fn a_clickhouse_profile_round_trips_and_raises_the_schema_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.db");
    let saved = profile();
    Storage::open(&path).unwrap().save_profile(&saved).unwrap();
    let loaded = Storage::open(&path)
        .unwrap()
        .profile("ch")
        .unwrap()
        .unwrap();
    assert_eq!(loaded, saved);
    assert_eq!(loaded.configuration.driver_id(), "clickhouse");
    assert_eq!(
        serde_json::to_value(&loaded).unwrap()["configuration"]["driver"],
        "clickhouse"
    );
    let choscordb_driver_api::ConnectionOptions::ClickHouse {
        port,
        database,
        tls,
        root_certificate,
        tls_identity,
        ..
    } = loaded.configuration.connection_options(None, None)
    else {
        panic!("a ClickHouse profile must open ClickHouse options");
    };
    assert_eq!((port, database.as_str()), (8443, "events"));
    assert_eq!(tls, TlsMode::VerifyCa);
    assert_eq!(root_certificate, Some("/ca.pem".into()));
    assert_eq!(
        tls_identity.map(|identity| (identity.path, identity.key_path)),
        Some(("/client.pem".into(), Some("/client.key".into())))
    );
    let version: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT max(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(version, 8);
}

#[test]
fn a_clickhouse_profile_needs_a_tcp_host_but_no_user_and_no_database() {
    let mut storage = Storage::in_memory().unwrap();
    let edited = |host: &str, port: u16, user: &str, database: &str| {
        let mut edited = profile();
        if let ProfileConfiguration::ClickHouse {
            host: saved_host,
            port: saved_port,
            user: saved_user,
            database: saved_database,
            tls,
            ..
        } = &mut edited.configuration
        {
            *saved_host = host.into();
            *saved_port = port;
            *saved_user = user.into();
            *saved_database = database.into();
            tls.mode = TlsMode::Prefer;
        }
        edited
    };
    for invalid in [
        edited("/var/run/clickhouse.sock", 8123, "reader", "events"),
        edited("db.example", 0, "reader", "events"),
        edited("http://db.example", 8123, "reader", "events"),
    ] {
        assert!(storage.save_profile(&invalid).is_err());
    }
    storage
        .save_profile(&edited("db.example", 8123, "", ""))
        .unwrap();
}
