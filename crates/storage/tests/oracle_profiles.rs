use choscordb_storage::{ConnectionProfile, OracleService, ProfileConfiguration, Storage, TlsMode};

fn profile(id: &str, driver: &str) -> ConnectionProfile {
    let configuration = if driver == "oracle" {
        serde_json::json!({"driver":"oracle", "host":"db.example", "port":1521,
        "service":{"service_name":"FREEPDB1"}, "user":"reader", "tls":"Require"})
    } else {
        serde_json::json!({"driver":driver, "host":"db.example", "port":3306,
        "database":"inventory", "user":"reader",
        "tls":{"mode":"Prefer", "root_certificate_path":null}})
    };
    serde_json::from_value(
        serde_json::json!({"id":id, "name":"Server", "group_id":null,
        "credential_ref":null, "configuration":configuration}),
    )
    .unwrap()
}

fn schema_version(path: &std::path::Path) -> i64 {
    rusqlite::Connection::open(path)
        .unwrap()
        .query_row("SELECT max(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn oracle_profile_round_trips_with_its_service_and_tls_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.db");
    let saved = profile("ora", "oracle");
    Storage::open(&path).unwrap().save_profile(&saved).unwrap();
    let loaded = Storage::open(&path)
        .unwrap()
        .profile("ora")
        .unwrap()
        .unwrap();
    assert_eq!(loaded, saved);
    assert_eq!(loaded.configuration.driver_id(), "oracle");
    let choscordb_driver_api::ConnectionOptions::Oracle {
        port,
        service,
        user,
        tls,
        root_certificate,
        tls_identity,
        ..
    } = loaded.configuration.connection_options(None, None)
    else {
        panic!("an Oracle profile must open Oracle options");
    };
    assert_eq!(port, 1521);
    assert_eq!(service, OracleService::ServiceName("FREEPDB1".into()));
    assert_eq!(user, "reader");
    assert_eq!(tls, TlsMode::Require);
    assert!(root_certificate.is_none() && tls_identity.is_none());
}

#[test]
fn oracle_sid_profile_keeps_the_sid() {
    let mut saved = profile("ora", "oracle");
    let ProfileConfiguration::Oracle { service, .. } = &mut saved.configuration else {
        unreachable!();
    };
    *service = OracleService::Sid("FREE".into());
    let mut storage = Storage::in_memory().unwrap();
    storage.save_profile(&saved).unwrap();
    assert_eq!(storage.profile("ora").unwrap().unwrap(), saved);
}

#[test]
fn oracle_profiles_need_a_user_a_valid_service_and_a_tcp_host() {
    let mut storage = Storage::in_memory().unwrap();
    let changes: [fn(&mut ProfileConfiguration); 3] = [
        |configuration| {
            if let ProfileConfiguration::Oracle { user, .. } = configuration {
                user.clear();
            }
        },
        |configuration| {
            if let ProfileConfiguration::Oracle { service, .. } = configuration {
                *service = OracleService::ServiceName("bad name".into());
            }
        },
        |configuration| {
            if let ProfileConfiguration::Oracle { host, .. } = configuration {
                *host = "/var/run/oracle.sock".into();
            }
        },
    ];
    for change in changes {
        let mut invalid = profile("ora", "oracle");
        change(&mut invalid.configuration);
        assert!(storage.save_profile(&invalid).is_err());
    }
    assert!(storage.profiles().unwrap().is_empty());
}

#[test]
fn oracle_profiles_store_no_certificate_files() {
    let mut value = serde_json::to_value(profile("ora", "oracle")).unwrap();
    value["configuration"]["tls"] =
        serde_json::json!({"mode":"Require", "root_certificate_path":"/ca.pem"});
    assert!(serde_json::from_value::<ConnectionProfile>(value).is_err());
}

#[test]
fn the_first_oracle_save_raises_the_schema_version_above_mariadb() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.db");
    let mut storage = Storage::open(&path).unwrap();
    storage.save_profile(&profile("maria", "mariadb")).unwrap();
    drop(storage);
    assert_eq!(schema_version(&path), 4);

    let mut storage = Storage::open(&path).unwrap();
    storage.save_profile(&profile("ora", "oracle")).unwrap();
    storage.save_profile(&profile("ora", "oracle")).unwrap();
    storage.save_profile(&profile("maria", "mariadb")).unwrap();
    drop(storage);
    assert_eq!(schema_version(&path), 5);
    assert_eq!(Storage::open(&path).unwrap().profiles().unwrap().len(), 2);
}

#[test]
fn a_rejected_oracle_save_leaves_the_schema_version_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.db");
    let mut invalid = profile("ora", "oracle");
    invalid.name = String::new();
    assert!(
        Storage::open(&path)
            .unwrap()
            .save_profile(&invalid)
            .is_err()
    );
    assert_eq!(schema_version(&path), 3);
}
