use choscordb_core::profile_draft::{
    DraftAction, DraftField, DraftSecrets, ORACLE_CONNECT_BY, ProfileDraft, SecretDraft, SecretUse,
    TLS_MODES, default_port, duplicate_identity, field_error, has_saved_credentials, held_secrets,
    host_for_driver, normalize, port_for_driver, private_key_text_error, saved_action, secret_use,
    tls_off_help, with_defaults,
};
use choscordb_driver_api::SignInLabels;

fn server(driver: &str) -> ProfileDraft {
    ProfileDraft {
        id: "id".into(),
        name: "Server".into(),
        driver: driver.into(),
        host: "db.example".into(),
        port: 5432,
        user: "app".into(),
        tls: "prefer".into(),
        ssh_port: 22,
        ssh_authentication: "agent".into(),
        ssh_identity_source: "file".into(),
        ..Default::default()
    }
}

fn ssh(mut draft: ProfileDraft, authentication: &str) -> ProfileDraft {
    draft.ssh_enabled = true;
    draft.ssh_host = "bastion".into();
    draft.ssh_user = "operator".into();
    draft.ssh_authentication = authentication.into();
    draft
}

fn secret(text: &str, modified: bool) -> SecretDraft<'_> {
    SecretDraft { text, modified }
}

fn field(draft: &ProfileDraft, secrets: &DraftSecrets<'_>) -> Option<DraftField> {
    field_error(draft, secrets).map(|error| error.field)
}

#[test]
fn server_drivers_use_their_standard_ports() {
    assert_eq!(default_port("postgres"), 5432);
    assert_eq!(default_port("mysql"), 3306);
    assert_eq!(default_port("mariadb"), 3306);
}

#[test]
fn switching_driver_moves_only_a_default_port() {
    assert_eq!(port_for_driver(5432, "mysql"), 3306);
    assert_eq!(port_for_driver(3306, "postgres"), 5432);
    assert_eq!(port_for_driver(6543, "mysql"), 6543);
    assert_eq!(port_for_driver(5432, "mariadb"), 3306);
    assert_eq!(port_for_driver(3306, "mariadb"), 3306);
    assert_eq!(port_for_driver(5432, "sqlite"), 5432);
}

#[test]
fn new_and_legacy_drafts_get_form_defaults() {
    let filled = with_defaults(ProfileDraft::default());
    assert_eq!(filled.driver, "sqlite");
    assert_eq!(filled.host, "localhost");
    assert_eq!(filled.port, 5432);
    assert_eq!(filled.tls, "prefer");
    assert_eq!(filled.ssh_port, 22);
    assert_eq!(filled.ssh_authentication, "agent");
    assert_eq!(filled.ssh_identity_source, "file");

    let mysql = with_defaults(ProfileDraft {
        driver: "mysql".into(),
        ..Default::default()
    });
    assert_eq!(mysql.port, 3306);

    let legacy_key = with_defaults(ProfileDraft {
        driver: "postgres".into(),
        host: "saved.example".into(),
        port: 6000,
        tls: "require".into(),
        ssh_identity_file: "/keys/id".into(),
        ..Default::default()
    });
    assert_eq!(legacy_key.ssh_authentication, "public_key");
    assert_eq!(legacy_key.host, "saved.example");
    assert_eq!(legacy_key.port, 6000);
    assert_eq!(legacy_key.tls, "require");
}

#[test]
fn normalizing_assigns_an_id_and_drops_removed_settings() {
    let original = server("postgres");
    let mut edited = original.clone();
    edited.id.clear();
    edited.proxy_options = r#"{"protocol":"socks5"}"#.into();
    edited.proxy_credential_ref = "proxy-ref".into();
    let normalized = normalize(&original, edited, &DraftSecrets::default());
    assert!(!normalized.id.is_empty());
    assert_ne!(normalized.id, "id");
    assert!(normalized.proxy_options.is_empty());
    assert!(normalized.proxy_credential_ref.is_empty());

    let kept = normalize(&original, original.clone(), &DraftSecrets::default());
    assert_eq!(kept.id, "id");
}

#[test]
fn sqlite_never_keeps_an_ssh_tunnel() {
    let mut original = ssh(server("postgres"), "agent");
    original.driver = "sqlite".into();
    let normalized = normalize(&original, original.clone(), &DraftSecrets::default());
    assert!(!normalized.ssh_enabled);
}

#[test]
fn clearing_the_password_field_forgets_the_saved_password() {
    let mut original = server("postgres");
    original.credential_ref = "saved".into();
    let cleared = normalize(
        &original,
        original.clone(),
        &DraftSecrets {
            database: secret("", true),
            ..Default::default()
        },
    );
    assert!(cleared.credential_ref.is_empty());
    let untouched = normalize(&original, original.clone(), &DraftSecrets::default());
    assert_eq!(untouched.credential_ref, "saved");
}

#[test]
fn changing_ssh_authentication_or_key_file_forgets_the_saved_ssh_secret() {
    let mut original = ssh(server("postgres"), "public_key");
    original.ssh_identity_file = "/keys/a".into();
    original.ssh_credential_ref = "ssh-saved".into();

    let same = normalize(&original, original.clone(), &DraftSecrets::default());
    assert_eq!(same.ssh_credential_ref, "ssh-saved");

    let mut other_file = original.clone();
    other_file.ssh_identity_file = "/keys/b".into();
    assert!(
        normalize(&original, other_file, &DraftSecrets::default())
            .ssh_credential_ref
            .is_empty()
    );

    let password = ssh(original.clone(), "password");
    let normalized = normalize(&original, password, &DraftSecrets::default());
    assert!(normalized.ssh_credential_ref.is_empty());
    assert!(normalized.ssh_identity_file.is_empty());
}

#[test]
fn inline_keys_keep_their_reference_only_while_inline_public_key_is_selected() {
    let mut original = ssh(server("postgres"), "public_key");
    original.ssh_identity_source = "inline".into();
    original.ssh_private_key_ref = "key-saved".into();

    let same = normalize(&original, original.clone(), &DraftSecrets::default());
    assert_eq!(same.ssh_private_key_ref, "key-saved");
    assert!(same.ssh_identity_file.is_empty());

    let mut file = original.clone();
    file.ssh_identity_source = "file".into();
    file.ssh_identity_file = "/keys/a".into();
    let normalized = normalize(&original, file, &DraftSecrets::default());
    assert!(normalized.ssh_private_key_ref.is_empty());
    assert_eq!(normalized.ssh_identity_file, "/keys/a");

    let agent = ssh(original.clone(), "agent");
    let normalized = normalize(&original, agent, &DraftSecrets::default());
    assert!(normalized.ssh_private_key_ref.is_empty());
    assert_eq!(normalized.ssh_identity_source, "file");
}

#[test]
fn secrets_apply_only_to_the_transport_that_uses_them() {
    assert_eq!(
        secret_use(&ProfileDraft {
            driver: "sqlite".into(),
            ..Default::default()
        }),
        SecretUse::default()
    );
    let mut draft = ssh(server("mysql"), "agent");
    draft.tls_client_identity = "/certs/client.p12".into();
    assert_eq!(
        secret_use(&draft),
        SecretUse {
            database: true,
            ssh: false,
            tls: true,
            ssh_private_key: false
        }
    );
    draft.ssh_authentication = "public_key".into();
    draft.ssh_identity_source = "inline".into();
    let used = secret_use(&draft);
    assert!(used.ssh && used.ssh_private_key);
}

#[test]
fn secrets_that_are_not_saved_stay_in_the_form_only_when_the_connection_uses_them() {
    let typed = DraftSecrets {
        database: secret("db", true),
        ssh: secret("ssh", true),
        tls: secret("tls", true),
        ssh_private_key: secret("key", true),
    };
    let held = |draft: &ProfileDraft| {
        let kept = held_secrets(draft, false, &typed).unwrap();
        [kept.database, kept.ssh, kept.tls, kept.ssh_private_key]
            .map(|kept| (kept.text.to_owned(), kept.modified))
    };
    let kept = |text: &str| (text.to_owned(), true);
    let dropped = || (String::new(), false);
    assert_eq!(
        held(&ssh(server("mysql"), "agent")),
        [kept("db"), dropped(), dropped(), dropped()]
    );
    let mut every = ssh(server("mysql"), "public_key");
    every.ssh_identity_source = "inline".into();
    every.tls_client_identity = "/certs/client.p12".into();
    assert_eq!(
        held(&every),
        [kept("db"), kept("ssh"), kept("tls"), kept("key")]
    );
    assert!(held_secrets(&every, true, &typed).is_none());
}

#[test]
fn saving_replaces_typed_secrets_and_keeps_untouched_saved_ones() {
    use DraftAction::{Clear, Keep, Replace};
    assert_eq!(
        saved_action(true, true, secret("pw", false), false),
        Replace
    );
    assert_eq!(saved_action(true, true, secret("pw", true), true), Replace);
    assert_eq!(saved_action(true, true, secret("", true), true), Clear);
    assert_eq!(saved_action(true, true, secret("", false), true), Keep);
    assert_eq!(saved_action(true, true, secret("", false), false), Clear);
    assert_eq!(saved_action(true, false, secret("pw", true), true), Clear);
    assert_eq!(saved_action(false, true, secret("pw", true), true), Clear);
}

#[test]
fn saved_references_report_saved_credentials() {
    assert!(!has_saved_credentials(&server("postgres")));
    for draft in [
        ProfileDraft {
            credential_ref: "a".into(),
            ..Default::default()
        },
        ProfileDraft {
            ssh_credential_ref: "a".into(),
            ..Default::default()
        },
        ProfileDraft {
            ssh_private_key_ref: "a".into(),
            ..Default::default()
        },
        ProfileDraft {
            tls_credential_ref: "a".into(),
            ..Default::default()
        },
        ProfileDraft {
            has_ssh_hop_credentials: true,
            ..Default::default()
        },
    ] {
        assert!(has_saved_credentials(&draft));
    }
}

#[test]
fn invalid_drafts_report_the_field_to_fix() {
    let none = DraftSecrets::default();
    let mut unnamed = server("postgres");
    unnamed.name = "  ".into();
    assert_eq!(field(&unnamed, &none), Some(DraftField::Name));

    let mut long_name = server("postgres");
    long_name.name = "n".repeat(1025);
    assert_eq!(field(&long_name, &none), Some(DraftField::Name));

    let sqlite = |path: &str| ProfileDraft {
        name: "Local".into(),
        driver: "sqlite".into(),
        path: path.into(),
        ..Default::default()
    };
    assert_eq!(field(&sqlite(" "), &none), Some(DraftField::Path));
    assert_eq!(
        field(&sqlite("file:db?mode=bogus"), &none),
        Some(DraftField::Path)
    );
    assert_eq!(field(&sqlite(":memory:"), &none), None);

    for host in [
        "",
        "postgres://",
        "user@",
        "host:port",
        "a b",
        "[::1]:5432",
        "[invalid]",
    ] {
        let mut draft = server("postgres");
        draft.host = host.into();
        assert_eq!(field(&draft, &none), Some(DraftField::Host), "{host}");
    }
    let mut ipv6 = server("postgres");
    ipv6.host = "::1".into();
    assert_eq!(field(&ipv6, &none), None);

    let mut socket = ssh(server("postgres"), "agent");
    socket.host = "/var/run/postgresql".into();
    assert_eq!(field(&socket, &none), Some(DraftField::SshEnabled));
    let mut verified_socket = server("postgres");
    verified_socket.host = "/var/run/postgresql".into();
    verified_socket.tls = "verify_full".into();
    assert_eq!(field(&verified_socket, &none), Some(DraftField::Host));

    let mut no_user = server("postgres");
    no_user.user.clear();
    assert_eq!(field(&no_user, &none), Some(DraftField::User));
    let mut anonymous_mysql = server("mysql");
    anonymous_mysql.user.clear();
    assert_eq!(field(&anonymous_mysql, &none), None);

    let mut ssh_host = ssh(server("postgres"), "agent");
    ssh_host.ssh_host = "operator@bastion".into();
    assert_eq!(field(&ssh_host, &none), Some(DraftField::SshHost));
    let mut ssh_user = ssh(server("postgres"), "agent");
    ssh_user.ssh_user.clear();
    assert_eq!(field(&ssh_user, &none), Some(DraftField::SshUser));
    let key_file = ssh(server("postgres"), "public_key");
    assert_eq!(field(&key_file, &none), Some(DraftField::SshIdentityFile));

    let password = ssh(server("postgres"), "password");
    assert_eq!(field(&password, &none), Some(DraftField::SshSecret));
    let typed = DraftSecrets {
        ssh: secret("pw", true),
        ..Default::default()
    };
    assert_eq!(field(&password, &typed), None);
    let mut saved = password.clone();
    saved.ssh_credential_ref = "saved".into();
    assert_eq!(field(&saved, &none), None);
}

#[test]
fn oversized_secrets_report_their_own_field() {
    let large = "x".repeat(16 * 1024 + 1);
    let draft = server("postgres");
    let secrets = DraftSecrets {
        database: secret(&large, true),
        ..Default::default()
    };
    let error = field_error(&draft, &secrets).expect("oversized password");
    assert_eq!(error.field, DraftField::Password);
    assert!(error.message.contains("Credential exceeds"));

    let sqlite = ProfileDraft {
        name: "Local".into(),
        driver: "sqlite".into(),
        path: ":memory:".into(),
        ..Default::default()
    };
    assert_eq!(field_error(&sqlite, &secrets), None);

    let mut identity = server("postgres");
    identity.tls_client_identity = "/certs/client.p12".into();
    let tls = DraftSecrets {
        tls: secret(&large, true),
        ..Default::default()
    };
    assert_eq!(field(&identity, &tls), Some(DraftField::TlsSecret));
}

#[test]
fn a_duplicate_gets_a_fresh_id_and_a_copy_name() {
    let (first, name) = duplicate_identity("Reporting");
    let (second, _) = duplicate_identity("Reporting");
    assert_eq!(name, "Reporting copy");
    assert!(!first.is_empty());
    assert_ne!(first, second);
}

#[test]
fn defaults_give_a_new_profile_an_id_and_keep_an_existing_one() {
    let first = with_defaults(ProfileDraft::default());
    let second = with_defaults(ProfileDraft::default());
    assert_eq!(first.id.len(), 36);
    assert_ne!(first.id, second.id);
    assert_eq!(with_defaults(server("mysql")).id, "id");
}

#[test]
fn pasted_private_keys_must_be_bounded_text_without_nul() {
    let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nmaterial\n-----END OPENSSH PRIVATE KEY-----\n";
    assert_eq!(private_key_text_error(key), None);
    assert!(private_key_text_error(&"x".repeat(64 * 1024)).is_none());
    assert!(private_key_text_error(&"x".repeat(64 * 1024 + 1)).is_some());
    assert!(private_key_text_error("key\0material").is_some());
}

#[test]
fn driver_forms_describe_the_fields_each_driver_uses() {
    use choscordb_core::profile_draft::{DriverForm, driver_form};
    for (driver, file_example) in [
        ("sqlite", "/path/to/database.sqlite"),
        ("duckdb", "/path/to/database.duckdb"),
    ] {
        assert_eq!(
            driver_form(driver),
            DriverForm {
                file_example,
                ..DriverForm::default()
            }
        );
    }
    assert_eq!(
        driver_form("postgres"),
        DriverForm {
            file_example: "",
            server: true,
            user_optional: false,
            database_required: false,
            sign_in: SignInLabels::USUAL,
            database_help: "If empty, the database name is the username.",
            certificate_files: true,
            connect_by: &[],
            tls_modes: &TLS_MODES,
            tls_note: "",
        }
    );
    assert_eq!(
        driver_form("mysql"),
        DriverForm {
            file_example: "",
            server: true,
            user_optional: true,
            database_required: false,
            sign_in: SignInLabels::USUAL,
            database_help: "If empty, the connection opens no database.",
            certificate_files: true,
            connect_by: &[],
            tls_modes: &TLS_MODES,
            tls_note: "",
        }
    );
    assert_eq!(driver_form("mariadb"), driver_form("mysql"));
    assert_eq!(
        driver_form("oracle"),
        DriverForm {
            file_example: "",
            server: true,
            user_optional: false,
            database_required: true,
            sign_in: SignInLabels::USUAL,
            database_help: "",
            certificate_files: false,
            connect_by: &ORACLE_CONNECT_BY,
            tls_modes: &TLS_MODES[1..],
            tls_note: driver_form("oracle").tls_note,
        }
    );
    assert!(driver_form("oracle").tls_note.contains("Oracle Client"));
    assert_eq!(
        driver_form("sqlserver").database_help,
        "If empty, the connection opens the master database."
    );
    assert!(driver_form("sqlite").tls_modes.is_empty());
    let codes: Vec<_> = ORACLE_CONNECT_BY.iter().map(|choice| choice.code).collect();
    assert_eq!(codes, ["service_name", "sid"]);
}

fn oracle() -> ProfileDraft {
    ProfileDraft {
        port: 1521,
        database: "FREEPDB1".into(),
        connect_by: "service_name".into(),
        ..server("oracle")
    }
}

#[test]
fn oracle_uses_port_1521_and_connects_by_service_name_by_default() {
    assert_eq!(default_port("oracle"), 1521);
    assert_eq!(port_for_driver(5432, "oracle"), 1521);
    assert_eq!(port_for_driver(3306, "oracle"), 1521);
    assert_eq!(port_for_driver(1521, "postgres"), 5432);
    assert_eq!(port_for_driver(1521, "mysql"), 3306);
    assert_eq!(port_for_driver(1522, "oracle"), 1522);

    let filled = with_defaults(ProfileDraft {
        driver: "oracle".into(),
        ..Default::default()
    });
    assert_eq!(filled.port, 1521);
    assert_eq!(filled.connect_by, "service_name");
    let sid = with_defaults(ProfileDraft {
        connect_by: "sid".into(),
        ..oracle()
    });
    assert_eq!(sid.connect_by, "sid");
    assert!(with_defaults(server("postgres")).connect_by.is_empty());
}

#[test]
fn only_oracle_keeps_a_connect_by_choice() {
    let original = oracle();
    let kept = normalize(&original, original.clone(), &DraftSecrets::default());
    assert_eq!(kept.connect_by, "service_name");
    let switched = normalize(
        &original,
        ProfileDraft {
            driver: "postgres".into(),
            ..original.clone()
        },
        &DraftSecrets::default(),
    );
    assert!(switched.connect_by.is_empty());
    let back = normalize(
        &switched,
        ProfileDraft {
            driver: "oracle".into(),
            ..switched.clone()
        },
        &DraftSecrets::default(),
    );
    assert_eq!(back.connect_by, "service_name");
}

#[test]
fn oracle_drafts_need_a_user_and_a_valid_service_name_or_sid() {
    let secrets = DraftSecrets::default();
    assert_eq!(field(&oracle(), &secrets), None);
    assert_eq!(
        field(
            &ProfileDraft {
                connect_by: "sid".into(),
                database: "FREE".into(),
                ..oracle()
            },
            &secrets
        ),
        None
    );
    assert_eq!(
        field(
            &ProfileDraft {
                user: String::new(),
                ..oracle()
            },
            &secrets
        ),
        Some(DraftField::User)
    );
    for database in ["", "two words", ".leading"] {
        let error = field_error(
            &ProfileDraft {
                database: database.into(),
                ..oracle()
            },
            &secrets,
        )
        .unwrap();
        assert_eq!(error.field, DraftField::Database);
        assert!(error.message.contains("service name"), "{}", error.message);
    }
    let sid = field_error(
        &ProfileDraft {
            connect_by: "sid".into(),
            database: String::new(),
            ..oracle()
        },
        &secrets,
    )
    .unwrap();
    assert!(sid.message.contains("SID"), "{}", sid.message);
    assert_eq!(
        field(
            &ProfileDraft {
                connect_by: "tns".into(),
                ..oracle()
            },
            &secrets
        ),
        Some(DraftField::ConnectBy)
    );
    assert_eq!(DraftField::ConnectBy.key(), "connect_by");
    assert_eq!(DraftField::Database.key(), "database");
}

#[test]
fn oracle_drafts_reject_certificate_files() {
    let secrets = DraftSecrets::default();
    for draft in [
        ProfileDraft {
            root_certificate: "/ca.pem".into(),
            ..oracle()
        },
        ProfileDraft {
            tls_client_identity: "/client.p12".into(),
            ..oracle()
        },
    ] {
        let error = field_error(&draft, &secrets).unwrap();
        assert_eq!(error.field, DraftField::Tls);
        assert_eq!(DraftField::Tls.key(), "tls");
        assert!(error.message.contains("Oracle Client"), "{}", error.message);
    }
    let postgres = ProfileDraft {
        root_certificate: "/ca.pem".into(),
        ..server("postgres")
    };
    assert_eq!(field(&postgres, &secrets), None);
}

#[test]
fn oracle_drafts_use_ssh_and_the_database_password() {
    let used = secret_use(&ssh(oracle(), "password"));
    assert!(used.database && used.ssh);
    let normalized = normalize(&oracle(), ssh(oracle(), "agent"), &DraftSecrets::default());
    assert!(normalized.ssh_enabled);
}

fn with_tls(driver: &str, mode: &str) -> ProfileDraft {
    with_defaults(ProfileDraft {
        tls: mode.into(),
        ..server(driver)
    })
}

fn with_tls_files(driver: &str, mode: &str) -> ProfileDraft {
    ProfileDraft {
        root_certificate: "/ca.pem".into(),
        tls_client_identity: "/client.pem".into(),
        tls_client_key: "/client.key".into(),
        tls_credential_ref: "saved".into(),
        ..with_tls(driver, mode)
    }
}

#[test]
fn use_ssl_is_on_only_for_modes_that_always_encrypt() {
    for (mode, enabled) in [
        ("", false),
        ("disable", false),
        ("prefer", false),
        ("require", true),
        ("verify_ca", true),
        ("verify_full", true),
    ] {
        assert_eq!(with_tls("postgres", mode).tls_enabled, enabled, "{mode}");
    }
    assert!(tls_off_help("postgres", "prefer").contains("can be unencrypted"));
    assert!(tls_off_help("postgres", "disable").contains("not encrypted"));
    assert!(tls_off_help("oracle", "prefer").contains("not encrypted"));
}

#[test]
fn turning_ssl_on_picks_a_mode_that_the_driver_supports() {
    let secrets = DraftSecrets::default();
    for (driver, expected) in [("postgres", "require"), ("oracle", "verify_ca")] {
        let original = with_tls(driver, "prefer");
        let edited = ProfileDraft {
            tls_enabled: true,
            ..original.clone()
        };
        assert_eq!(normalize(&original, edited, &secrets).tls, expected);
    }
    let original = with_tls("mysql", "prefer");
    let edited = ProfileDraft {
        tls_enabled: true,
        tls: "verify_full".into(),
        ..original.clone()
    };
    assert_eq!(normalize(&original, edited, &secrets).tls, "verify_full");
}

#[test]
fn turning_ssl_off_drops_the_files_and_keeps_an_untouched_legacy_choice() {
    let secrets = DraftSecrets::default();
    let original = with_tls_files("postgres", "verify_full");
    let edited = ProfileDraft {
        tls_enabled: false,
        ..original.clone()
    };
    let normalized = normalize(&original, edited, &secrets);
    assert_eq!(normalized.tls, "prefer");
    assert!(normalized.root_certificate.is_empty());
    assert!(normalized.tls_client_identity.is_empty());
    assert!(normalized.tls_client_key.is_empty());
    assert!(normalized.tls_credential_ref.is_empty());
    for mode in ["disable", "prefer"] {
        let original = with_tls_files("postgres", mode);
        let normalized = normalize(&original, original.clone(), &secrets);
        assert_eq!(normalized.tls, mode);
        assert_eq!(normalized.tls_client_identity, "/client.pem");
        assert_eq!(normalized.tls_credential_ref, "saved");
    }
}

#[test]
fn a_new_client_certificate_drops_the_saved_key_password() {
    let secrets = DraftSecrets::default();
    let original = with_tls_files("mysql", "require");
    assert_eq!(
        normalize(&original, original.clone(), &secrets).tls_credential_ref,
        "saved"
    );
    let edited = ProfileDraft {
        tls_client_key: "/other.key".into(),
        ..original.clone()
    };
    assert!(
        normalize(&original, edited, &secrets)
            .tls_credential_ref
            .is_empty()
    );
}

#[test]
fn switching_to_oracle_drops_the_certificate_files() {
    let secrets = DraftSecrets::default();
    let original = with_tls_files("postgres", "verify_ca");
    let edited = ProfileDraft {
        driver: "oracle".into(),
        ..original.clone()
    };
    let normalized = normalize(&original, edited, &secrets);
    assert_eq!(normalized.tls, "verify_ca");
    assert!(normalized.root_certificate.is_empty());
    assert!(normalized.tls_client_identity.is_empty());
}

#[test]
fn ssl_drafts_explain_a_missing_certificate_and_an_impossible_host_check() {
    let secrets = DraftSecrets::default();
    let key_only = ProfileDraft {
        tls_client_identity: String::new(),
        ..with_tls_files("postgres", "require")
    };
    assert_eq!(
        field(&key_only, &secrets),
        Some(DraftField::TlsClientIdentity)
    );
    assert_eq!(DraftField::TlsClientIdentity.key(), "tls_client_identity");
    let tunneled = |mode: &str| {
        ssh(
            ProfileDraft {
                tls: mode.into(),
                ..oracle()
            },
            "agent",
        )
    };
    assert_eq!(
        field(&tunneled("verify_full"), &secrets),
        Some(DraftField::Tls)
    );
    assert_eq!(field(&tunneled("verify_ca"), &secrets), None);
}

#[test]
fn sql_server_drafts_offer_two_tls_modes_and_no_certificate_files() {
    let form = choscordb_core::profile_draft::driver_form("sqlserver");
    let codes: Vec<_> = form.tls_modes.iter().map(|mode| mode.code).collect();
    assert_eq!(codes, ["require", "verify_full"]);
    assert!(form.server && !form.certificate_files && !form.database_required);
    assert!(form.tls_note.contains("system certificates"));
    assert!(tls_off_help("sqlserver", "prefer").contains("login is encrypted"));
    assert_eq!(default_port("sqlserver"), 1433);
    assert_eq!(port_for_driver(5432, "sqlserver"), 1433);
    let secrets = DraftSecrets::default();
    let draft = ProfileDraft {
        port: 1433,
        ..server("sqlserver")
    };
    assert_eq!(field(&draft, &secrets), None);
    let error = field_error(
        &ProfileDraft {
            root_certificate: "/ca.pem".into(),
            ..draft
        },
        &secrets,
    )
    .unwrap();
    assert_eq!(error.field, DraftField::Tls);
    assert!(error.message.contains("SQL Server"), "{}", error.message);
}

#[test]
fn clickhouse_drafts_use_the_http_port_the_default_user_and_all_tls_modes() {
    use choscordb_core::profile_draft::{TLS_MODES, driver_form};
    let form = driver_form("clickhouse");
    assert!(form.server && form.user_optional && form.certificate_files);
    assert!(!form.database_required);
    assert_eq!(form.tls_modes, &TLS_MODES);
    assert!(form.tls_note.contains("8443"));
    assert_eq!(
        form.database_help,
        "If empty, the connection opens the default database."
    );
    assert_eq!(default_port("clickhouse"), 8123);
    assert_eq!(port_for_driver(5432, "clickhouse"), 8123);
    assert_eq!(port_for_driver(8123, "mysql"), 3306);
    assert_eq!(port_for_driver(8443, "clickhouse"), 8443);
    let secrets = DraftSecrets::default();
    let draft = ProfileDraft {
        user: String::new(),
        ..server("clickhouse")
    };
    assert_eq!(field(&draft, &secrets), None);
    assert_eq!(with_defaults(draft.clone()).user, "default");
    let error = field_error(
        &ProfileDraft {
            host: "/var/run/clickhouse.sock".into(),
            ..draft
        },
        &secrets,
    )
    .unwrap();
    assert_eq!(error.field, DraftField::Host);
    assert!(error.message.starts_with("Host must be a hostname"));
}

#[test]
fn the_host_follows_the_driver_until_the_user_changes_it() {
    let amazon = "dynamodb.us-east-1.amazonaws.com";
    assert_eq!(host_for_driver("localhost", "dynamodb"), amazon);
    assert_eq!(host_for_driver(amazon, "postgres"), "localhost");
    assert_eq!(host_for_driver("localhost", "mysql"), "localhost");
    assert_eq!(host_for_driver("db.internal", "dynamodb"), "db.internal");
}

#[test]
fn the_form_names_the_sign_in_values_that_the_service_uses() {
    let dynamo = choscordb_core::profile_draft::driver_form("dynamodb").sign_in;
    assert_eq!(
        (dynamo.database, dynamo.user, dynamo.password),
        ("Region", "Access key ID", "Secret access key")
    );
    assert_eq!(
        choscordb_core::profile_draft::driver_form("cassandra")
            .sign_in
            .database,
        "Keyspace"
    );
    assert_eq!(
        choscordb_core::profile_draft::driver_form("influxdb")
            .sign_in
            .password,
        "Password or token"
    );
    assert_eq!(
        choscordb_core::profile_draft::driver_form("postgres").sign_in,
        SignInLabels::USUAL
    );
    let draft = ProfileDraft {
        name: "Store".into(),
        driver: "dynamodb".into(),
        host: "localhost".into(),
        ..Default::default()
    };
    let error = field_error(&draft, &DraftSecrets::default()).unwrap();
    assert_eq!(error.message, "Enter the access key ID.");
}

#[test]
fn an_empty_host_asks_for_the_host() {
    let draft = ProfileDraft {
        name: "Shop".into(),
        driver: "postgres".into(),
        user: "app".into(),
        ..Default::default()
    };
    let message = |draft: &ProfileDraft| {
        field_error(draft, &DraftSecrets::default()).map(|error| error.message)
    };
    assert_eq!(message(&draft).as_deref(), Some("Enter the host."));
    let tunnel = ProfileDraft {
        host: "db".into(),
        ssh_enabled: true,
        ..draft
    };
    assert_eq!(message(&tunnel).as_deref(), Some("Enter the SSH host."));
}
