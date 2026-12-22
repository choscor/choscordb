use choscordb_bridge::*;

fn draft() -> ffi::ProfileDto {
    ffi::ProfileDto {
        id: "pg".into(),
        name: "TLS profile".into(),
        driver: "postgres".into(),
        host: "localhost".into(),
        port: 5432,
        user: "alice".into(),
        tls: "verify_full".into(),
        tls_client_identity: "/tmp/client.p12".into(),
        ..Default::default()
    }
}

#[test]
fn connection_dialog_rejects_removed_transport_settings() {
    let mut proxy = draft();
    proxy.proxy_options = r#"{"protocol":"socks5","host":"proxy.example","port":1080}"#.into();
    assert!(!validate_connection_profile(proxy).is_empty());

    for options in [
        r#"{"remote_host":"other.example"}"#,
        r#"{"local_port":5433}"#,
        r#"{"jump_hosts":[{"host":"jump.example","port":22,"user":"alice"}]}"#,
    ] {
        let mut profile = draft();
        profile.ssh_enabled = true;
        profile.ssh_host = "ssh.example".into();
        profile.ssh_port = 22;
        profile.ssh_user = "alice".into();
        profile.ssh_authentication = "agent".into();
        profile.ssh_options = options.into();
        assert!(
            !validate_connection_profile(profile).is_empty(),
            "{options}"
        );
    }
}

#[test]
fn only_the_engine_ssh_transport_policy_is_accepted() {
    let ssh = |options: String| {
        let mut profile = draft();
        profile.ssh_enabled = true;
        profile.ssh_host = "ssh.example".into();
        profile.ssh_port = 22;
        profile.ssh_user = "alice".into();
        profile.ssh_authentication = "agent".into();
        profile.ssh_options = options;
        validate_connection_profile(profile)
    };
    let policy = format!(
        r#"{{"share_tunnels":{},"server_alive_interval_seconds":30}}"#,
        cfg!(unix)
    );
    assert_eq!(ssh(policy), "");
    for other in [
        r#"{"server_alive_interval_seconds":0}"#.to_owned(),
        format!(r#"{{"share_tunnels":{}}}"#, !cfg!(unix)),
    ] {
        assert!(
            ssh(other.clone()).contains("no longer supported"),
            "{other}"
        );
    }
}

#[test]
fn connection_dialog_accepts_connection_timeout() {
    for seconds in [20, 27] {
        let mut profile = draft();
        profile.ssh_enabled = true;
        profile.ssh_host = "ssh.example".into();
        profile.ssh_port = 22;
        profile.ssh_user = "alice".into();
        profile.ssh_authentication = "agent".into();
        profile.ssh_options = format!(r#"{{"connect_timeout_seconds":{seconds}}}"#);
        assert!(validate_connection_profile(profile).is_empty(), "{seconds}");
    }
}

#[test]
fn session_timeout_overrides_invalid_saved_timeout_for_connection_attempt() {
    let invalid = || {
        let mut profile = draft();
        profile.ssh_enabled = true;
        profile.ssh_host = "ssh.example".into();
        profile.ssh_port = 22;
        profile.ssh_user = "alice".into();
        profile.ssh_authentication = "agent".into();
        profile.ssh_options = r#"{"connect_timeout_seconds":0}"#.into();
        profile
    };
    assert!(!validate_connection_profile(invalid()).is_empty());
    let mut saved = invalid();
    saved.session_connection_timeout_seconds = 42;
    assert!(!validate_connection_profile(saved).is_empty());
    let mut profile = invalid();
    profile.session_connection_timeout_seconds = 42;
    let mut engine = new_engine();
    let submitted = profile_test_credentials(
        &mut engine,
        profile,
        ffi::ProfileCredentialsDto::default(),
        77,
    );
    assert!(submitted.accepted, "{}", submitted.error);
}

#[test]
fn proxy_validation_rejects_unknown_fields_and_ignores_sqlite_stale_settings() {
    let mut profile = draft();
    profile.proxy_options = r#"{"host":"proxy","port":1080,"password":"secret-marker"}"#.into();
    let error = validate_connection_profile(profile);
    assert!(!error.is_empty());
    assert!(!error.contains("secret-marker"));
    let mut sqlite = draft();
    sqlite.driver = "sqlite".into();
    sqlite.path = ":memory:".into();
    sqlite.proxy_options = "obsolete-invalid-settings".into();
    assert!(validate_connection_profile(sqlite).is_empty());
}

fn event(engine: &mut BridgeEngine) -> ffi::BridgeEvent {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if let Some(event) = drain_events(engine).into_iter().next() {
            return event;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("missing event")
}
#[test]
fn tls_save_update_reaches_credential_store_without_exposing_password() {
    let mut engine = new_engine();
    let credentials = ffi::ProfileCredentialsDto {
        save_credentials: true,
        database_action: "keep".into(),
        ssh_action: "keep".into(),
        tls_action: "replace".into(),
        tls: "private-tls-password".into(),
        ..Default::default()
    };
    let submitted = profile_save_credentials(&mut engine, draft(), credentials, 71);
    assert!(submitted.accepted, "{}", submitted.error);
    let failed = event(&mut engine);
    assert_eq!(failed.kind, "profile_failed");
    assert_eq!(failed.request_token, 71);
    assert!(failed.error.contains("unavailable"));
    assert!(!failed.error.contains("private-tls-password"));
}

#[test]
fn unchecked_save_does_not_store_entered_secrets() {
    let mut engine = new_engine();
    let credentials = ffi::ProfileCredentialsDto {
        database_action: "replace".into(),
        database: "transient-only-password".into(),
        tls_action: "replace".into(),
        tls: "transient-only-tls".into(),
        ..Default::default()
    };
    let submitted = profile_save_credentials(&mut engine, draft(), credentials, 75);
    assert!(submitted.accepted, "{}", submitted.error);
    let saved = event(&mut engine);
    assert_eq!(saved.kind, "profile_saved");
    assert!(saved.profiles[0].credential_ref.is_empty());
    assert!(saved.profiles[0].tls_credential_ref.is_empty());
}

#[test]
fn disabled_ssh_ignores_stale_advanced_settings() {
    let mut engine = new_engine();
    let mut profile = draft();
    profile.ssh_options = "old invalid settings".into();
    profile.ssh_authentication = "obsolete".into();
    let submitted = profile_save(&mut engine, profile, 72);
    assert!(submitted.accepted, "{}", submitted.error);
    assert_eq!(event(&mut engine).kind, "profile_saved");
}

#[test]
fn trust_bridge_rejects_target_secrets_and_reports_fingerprint_failure_asynchronously() {
    let mut engine = new_engine();
    let mut profile = draft();
    profile.ssh_enabled = true;
    profile.ssh_host = "ssh.example".into();
    profile.ssh_port = 22;
    profile.ssh_user = "ssh-user".into();
    profile.ssh_authentication = "agent".into();
    let rejected = profile_inspect_ssh_host_keys(
        &mut engine,
        profile,
        ffi::ProfileCredentialsDto {
            ssh: "never-send-target".into(),
            has_ssh: true,
            ..Default::default()
        },
        "target",
        "",
        0,
        92,
    );
    assert!(!rejected.accepted);
    assert!(!rejected.error.contains("never-send-target"));

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("known_hosts");
    let candidate = serde_json::json!({
        "target":{"kind":"target"},"original_host":"ssh.example",
        "hostname":"ssh.example","port":22,"host_key_alias":null,
        "key_type":"ssh-ed25519","public_key":"invalid",
        "sha256":"SHA256:not-a-real-fingerprint"
    })
    .to_string();
    let submitted = approve_ssh_host_key(
        &mut engine,
        &candidate,
        "SHA256:different",
        path.to_str().unwrap(),
        93,
    );
    assert!(submitted.accepted, "{}", submitted.error);
    let failed = event(&mut engine);
    assert_eq!(failed.kind, "ssh_host_key_failed");
    assert_eq!(failed.request_token, 93);
    assert!(!path.exists());
}
#[test]
fn tls_and_ssh_profile_options_survive_save_reload() {
    let mut engine = new_engine();
    let mut profile = draft();
    profile.tls = "verify_ca".into();
    profile.root_certificate = "/tmp/ca.pem".into();
    profile.ssh_enabled = true;
    profile.ssh_host = "[::1]".into();
    profile.ssh_port = 2222;
    profile.ssh_user = "tunnel".into();
    profile.ssh_authentication = "agent".into();
    profile.ssh_options = "{}".into();
    let submitted = profile_save(&mut engine, profile, 73);
    assert!(submitted.accepted, "{}", submitted.error);
    let saved = event(&mut engine).profiles.pop().unwrap();
    assert_eq!(saved.tls, "verify_ca");
    assert_eq!(saved.tls_client_identity, "/tmp/client.p12");
    assert_eq!(saved.root_certificate, "/tmp/ca.pem");
    assert!(saved.database.is_empty());
    assert!(validate_connection_profile(saved).is_empty());
}
#[test]
fn test_and_connect_validate_transient_tls_secret() {
    for connect in [false, true] {
        let mut engine = new_engine();
        let credentials = ffi::ProfileCredentialsDto {
            tls: "x".repeat(16 * 1024 + 1),
            has_tls: true,
            ..Default::default()
        };
        let submitted = if connect {
            profile_connect_credentials(&mut engine, draft(), credentials)
        } else {
            profile_test_credentials(&mut engine, draft(), credentials, 74)
        };
        assert!(!submitted.accepted);
        assert_eq!(submitted.error, "Credential exceeds the supported size");
    }
}

#[test]
fn draft_validation_names_the_form_field_or_reports_the_profile_error() {
    let none = ffi::ProfileSecretDraftsDto::default();
    let mut host = draft();
    host.host = "user@db".into();
    let error = profile_draft_validate(host, &none);
    assert_eq!(error.field, "host");
    assert!(!error.message.is_empty());

    let mut advanced = draft();
    advanced.ssh_enabled = true;
    advanced.ssh_host = "ssh.example".into();
    advanced.ssh_port = 22;
    advanced.ssh_user = "alice".into();
    advanced.ssh_authentication = "agent".into();
    advanced.ssh_options = r#"{"local_port":5433}"#.into();
    let error = profile_draft_validate(advanced, &none);
    assert_eq!(error.field, "");
    assert!(
        error.message.contains("no longer supported"),
        "{}",
        error.message
    );

    let valid = profile_draft_validate(draft(), &none);
    assert_eq!((valid.field.as_str(), valid.message.as_str()), ("", ""));
}

#[test]
fn draft_credentials_follow_save_choice_and_transport() {
    let mut profile = draft();
    profile.credential_ref = "saved-db".into();
    let typed = ffi::ProfileSecretDraftsDto {
        save_credentials: true,
        tls: "identity".into(),
        tls_modified: true,
        ssh: "unused".into(),
        ssh_modified: true,
        ..Default::default()
    };
    let saved = profile_draft_credentials(&profile, &typed, true);
    assert_eq!(saved.database_action, "keep");
    assert_eq!(
        (saved.tls_action.as_str(), saved.tls.as_str()),
        ("replace", "identity")
    );
    assert_eq!(
        (saved.ssh_action.as_str(), saved.ssh.as_str()),
        ("clear", "")
    );

    let unchecked = ffi::ProfileSecretDraftsDto {
        save_credentials: false,
        ..typed
    };
    let saved = profile_draft_credentials(&profile, &unchecked, true);
    assert_eq!(saved.database_action, "clear");
    assert_eq!(saved.tls_action, "clear");

    let tested = profile_draft_credentials(&profile, &unchecked, false);
    assert!(tested.has_tls && !tested.has_ssh && !tested.has_database);
    assert_eq!(tested.tls, "identity");
}

#[test]
fn saving_a_profile_fills_the_fields_its_caller_left_empty() {
    let mut engine = new_engine();
    let profile = ffi::ProfileDto {
        id: "partial".into(),
        name: "Partial server".into(),
        driver: "mysql".into(),
        ..Default::default()
    };
    let submitted = profile_save(&mut engine, profile, 74);
    assert!(submitted.accepted, "{}", submitted.error);
    let saved = event(&mut engine).profiles.pop().unwrap();
    assert_eq!(saved.host, "localhost");
    assert_eq!(saved.port, 3306);
    assert_eq!(saved.tls, "prefer");
}

#[test]
fn draft_validation_reports_a_cleared_host_instead_of_defaulting_it() {
    let none = ffi::ProfileSecretDraftsDto::default();
    let mut cleared = draft();
    cleared.host.clear();
    assert_eq!(profile_draft_validate(cleared, &none).field, "host");
}

#[test]
fn mariadb_profiles_save_reload_as_mariadb_with_server_defaults() {
    let mut engine = new_engine();
    let profile = ffi::ProfileDto {
        id: "maria".into(),
        name: "MariaDB server".into(),
        driver: "mariadb".into(),
        tls: "require".into(),
        ..Default::default()
    };
    let submitted = profile_save(&mut engine, profile, 75);
    assert!(submitted.accepted, "{}", submitted.error);
    let saved = event(&mut engine).profiles.pop().unwrap();
    assert_eq!(saved.driver, "mariadb");
    assert_eq!(saved.host, "localhost");
    assert_eq!(saved.port, 3306);
    assert_eq!(saved.tls, "require");
    assert!(saved.user.is_empty() && saved.database.is_empty());
    assert!(validate_connection_profile(saved).is_empty());
}

fn oracle_draft() -> ffi::ProfileDto {
    ffi::ProfileDto {
        id: "ora".into(),
        name: "Oracle server".into(),
        driver: "oracle".into(),
        host: "db.example".into(),
        user: "scott".into(),
        database: "FREEPDB1".into(),
        connect_by: "service_name".into(),
        tls: "require".into(),
        ..Default::default()
    }
}

#[test]
fn oracle_profiles_save_reload_with_port_1521_and_their_connect_by_choice() {
    let mut engine = new_engine();
    for (token, connect_by, name) in [(76, "", "FREEPDB1"), (77, "sid", "FREE")] {
        let profile = ffi::ProfileDto {
            connect_by: connect_by.into(),
            database: name.into(),
            ..oracle_draft()
        };
        let submitted = profile_save(&mut engine, profile, token);
        assert!(submitted.accepted, "{}", submitted.error);
        let saved = event(&mut engine)
            .profiles
            .into_iter()
            .find(|profile| profile.id == "ora")
            .unwrap();
        assert_eq!(saved.driver, "oracle");
        assert_eq!(saved.port, 1521);
        assert_eq!(saved.tls, "require");
        assert_eq!(saved.user, "scott");
        assert_eq!(saved.database, name);
        assert_eq!(
            saved.connect_by,
            if connect_by.is_empty() {
                "service_name"
            } else {
                connect_by
            }
        );
        assert!(saved.root_certificate.is_empty() && saved.tls_client_identity.is_empty());
        assert!(validate_connection_profile(saved).is_empty());
    }
}

#[test]
fn oracle_drafts_report_the_field_to_fix() {
    let none = ffi::ProfileSecretDraftsDto::default();
    assert_eq!(profile_draft_validate(oracle_draft(), &none).message, "");
    let mut empty = oracle_draft();
    empty.database.clear();
    assert_eq!(profile_draft_validate(empty, &none).field, "database");
    let mut unknown = oracle_draft();
    unknown.connect_by = "tns".into();
    assert_eq!(profile_draft_validate(unknown, &none).field, "connect_by");
    let mut user = oracle_draft();
    user.user.clear();
    assert_eq!(profile_draft_validate(user, &none).field, "user");
    for change in [
        |profile: &mut ffi::ProfileDto| profile.root_certificate = "/ca.pem".into(),
        |profile: &mut ffi::ProfileDto| profile.tls_client_identity = "/client.p12".into(),
    ] {
        let certificate = || {
            let mut profile = oracle_draft();
            change(&mut profile);
            profile
        };
        let error = profile_draft_validate(certificate(), &none);
        assert_eq!(error.field, "tls");
        assert!(error.message.contains("Oracle Client"), "{}", error.message);
        assert!(validate_connection_profile(certificate()).contains("Oracle Client"));
    }
}

#[test]
fn sql_server_profiles_save_reload_and_refuse_certificate_files() {
    let draft = || ffi::ProfileDto {
        id: "ms".into(),
        name: "SQL Server".into(),
        driver: "sqlserver".into(),
        host: "db.example".into(),
        user: "sa".into(),
        tls: "verify_full".into(),
        ..Default::default()
    };
    let mut engine = new_engine();
    let submitted = profile_save(&mut engine, draft(), 78);
    assert!(submitted.accepted, "{}", submitted.error);
    let saved = event(&mut engine)
        .profiles
        .into_iter()
        .find(|profile| profile.id == "ms")
        .unwrap();
    assert_eq!(saved.driver, "sqlserver");
    assert_eq!(saved.port, 1433);
    assert_eq!(saved.tls, "verify_full");
    assert!(saved.database.is_empty() && saved.connect_by.is_empty());
    assert!(validate_connection_profile(saved).is_empty());
    let mut certificate = draft();
    certificate.root_certificate = "/ca.pem".into();
    assert!(validate_connection_profile(certificate).contains("SQL Server"));
}

#[test]
fn a_clickhouse_profile_keeps_its_certificate_files_and_names_the_default_user() {
    let mut engine = new_engine();
    let submitted = profile_save(
        &mut engine,
        ffi::ProfileDto {
            id: "ch".into(),
            name: "ClickHouse".into(),
            driver: "clickhouse".into(),
            host: "db.example".into(),
            tls: "verify_ca".into(),
            root_certificate: "/ca.pem".into(),
            tls_client_identity: "/client.pem".into(),
            tls_client_key: "/client.key".into(),
            ..Default::default()
        },
        79,
    );
    assert!(submitted.accepted, "{}", submitted.error);
    let saved = event(&mut engine)
        .profiles
        .into_iter()
        .find(|profile| profile.id == "ch")
        .unwrap();
    assert_eq!(saved.driver, "clickhouse");
    assert_eq!((saved.port, saved.user.as_str()), (8123, "default"));
    assert_eq!(saved.tls, "verify_ca");
    assert_eq!(saved.root_certificate, "/ca.pem");
    assert_eq!(saved.tls_client_identity, "/client.pem");
    assert_eq!(saved.tls_client_key, "/client.key");
    assert!(validate_connection_profile(saved).is_empty());
}

struct Events(std::collections::VecDeque<ffi::BridgeEvent>);
impl Events {
    fn next(&mut self, engine: &mut BridgeEngine) -> ffi::BridgeEvent {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while self.0.is_empty() {
            assert!(std::time::Instant::now() < deadline, "missing event");
            self.0.extend(drain_events(engine));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.0.pop_front().unwrap()
    }
    fn connect_saved(&mut self, engine: &mut BridgeEngine) -> u64 {
        let profile = ffi::ProfileDto {
            id: "saved".into(),
            name: "Saved".into(),
            driver: "sqlite".into(),
            path: ":memory:".into(),
            ..Default::default()
        };
        let submitted = profile_connect(engine, profile);
        assert!(submitted.accepted, "{}", submitted.error);
        while self.next(engine).kind != "connected" {}
        submitted.id
    }
    fn expand(&mut self, engine: &mut BridgeEngine, connection: u64, fresh: bool) -> Vec<bool> {
        let submitted = metadata_page_request(engine, connection, "", 5, 0, fresh);
        assert!(submitted.accepted, "{}", submitted.error);
        let mut shown = Vec::new();
        loop {
            let event = self.next(engine);
            assert_ne!(event.kind, "metadata_failed", "{}", event.error);
            if event.kind == "metadata" {
                shown.push(event.metadata_cached);
                if !event.metadata_cached {
                    return shown;
                }
            }
        }
    }
}

#[test]
fn a_fresh_navigator_page_skips_the_saved_children() {
    let mut engine = new_engine();
    let mut events = Events(Default::default());
    let connection = events.connect_saved(&mut engine);
    assert_eq!(events.expand(&mut engine, connection, false), [false]);
    assert!(disconnect(&mut engine, connection).accepted);
    while events.next(&mut engine).kind != "disconnected" {}
    let connection = events.connect_saved(&mut engine);
    assert_eq!(events.expand(&mut engine, connection, true), [false]);
    assert_eq!(events.expand(&mut engine, connection, false), [true, false]);
}

#[test]
fn draft_normalization_derives_the_tags_from_the_edited_environment_and_color() {
    let none = ffi::ProfileSecretDraftsDto::default();
    let mut original = draft();
    original.environment = "production".into();
    let original = profile_draft_normalize(draft(), original, &none);
    let edited_draft = || {
        let mut value = draft();
        value.environment = String::new();
        value.color = "green".into();
        value
    };
    assert_eq!(
        (original.tone.as_str(), original.tag_label.as_str()),
        ("danger", "Production")
    );

    let mut original_again = draft();
    original_again.environment = "production".into();
    let normalized = profile_draft_normalize(original_again, edited_draft(), &none);
    assert_eq!(normalized.tone, "success");
    assert_eq!(normalized.tag_label, "");
    assert_eq!(normalized.chip_label, draft().name);

    let mut edited = edited_draft();
    edited.color = "automatic".into();
    let plain = profile_draft_normalize(draft(), edited, &none);
    assert_eq!(
        (
            plain.tone.as_str(),
            plain.tag_label.as_str(),
            plain.chip_label.as_str()
        ),
        ("", "", "")
    );
}

#[test]
fn a_profile_keeps_a_listed_row_limit_and_rejects_another() {
    let none = ffi::ProfileSecretDraftsDto::default();
    let mut listed = draft();
    listed.row_limit = 500;
    assert_eq!(profile_draft_validate(listed, &none).message, "");
    let mut other = draft();
    other.row_limit = 123;
    assert_eq!(
        profile_draft_validate(other, &none).message,
        "Invalid connection options. The row limit is not one of the listed choices."
    );
}

#[test]
fn tag_options_name_the_safety_levels_a_session_cannot_choose() {
    let options = choscordb_bridge::profile_tag_options();
    let reasons: Vec<_> = options
        .session_safety
        .iter()
        .map(|rule| {
            (
                rule.code.as_str(),
                rule.unavailable.as_str(),
                rule.locks_session,
            )
        })
        .collect();
    assert_eq!(
        reasons,
        [
            ("silent", "", false),
            ("confirm_writes", "", false),
            ("confirm_all", "", false),
            (
                "read_only",
                "Edit the connection to set Read-only. The connection then rejects all writes.",
                true
            ),
        ]
    );
}
