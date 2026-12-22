use choscordb_storage::{ConnectionProfile, ProfileConfiguration, Storage, TlsMode};

fn profile() -> ConnectionProfile {
    serde_json::from_value(
        serde_json::json!({"id":"ms", "name":"Server", "group_id":null, "credential_ref":null,
        "configuration":{"driver":"sqlserver", "host":"db.example", "port":1433,
        "database":"inventory", "user":"reader", "tls":"VerifyFull"}}),
    )
    .unwrap()
}

#[test]
fn a_sql_server_profile_round_trips_and_raises_the_schema_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.db");
    let saved = profile();
    Storage::open(&path).unwrap().save_profile(&saved).unwrap();
    let loaded = Storage::open(&path)
        .unwrap()
        .profile("ms")
        .unwrap()
        .unwrap();
    assert_eq!(loaded, saved);
    assert_eq!(loaded.configuration.driver_id(), "sqlserver");
    let choscordb_driver_api::ConnectionOptions::SqlServer {
        port,
        database,
        tls,
        root_certificate,
        tls_identity,
        ..
    } = loaded.configuration.connection_options(None, None)
    else {
        panic!("a SQL Server profile must open SQL Server options");
    };
    assert_eq!((port, database.as_str()), (1433, "inventory"));
    assert_eq!(tls, TlsMode::VerifyFull);
    assert!(root_certificate.is_none() && tls_identity.is_none());
    let version: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT max(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(version, 6);
}

#[test]
fn a_sql_server_profile_needs_a_user_and_a_tcp_host_but_no_database() {
    let mut storage = Storage::in_memory().unwrap();
    let changes: [fn(&mut ProfileConfiguration); 3] = [
        |configuration| {
            if let ProfileConfiguration::SqlServer { user, .. } = configuration {
                user.clear();
            }
        },
        |configuration| {
            if let ProfileConfiguration::SqlServer { host, .. } = configuration {
                *host = "/var/run/mssql.sock".into();
            }
        },
        |configuration| {
            if let ProfileConfiguration::SqlServer { port, .. } = configuration {
                *port = 0;
            }
        },
    ];
    for change in changes {
        let mut invalid = profile();
        change(&mut invalid.configuration);
        assert!(storage.save_profile(&invalid).is_err());
    }
    let mut no_database = profile();
    if let ProfileConfiguration::SqlServer { database, .. } = &mut no_database.configuration {
        database.clear();
    }
    storage.save_profile(&no_database).unwrap();
}
