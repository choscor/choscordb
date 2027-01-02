use choscordb_driver_api::*;
use choscordb_driver_oracle::OracleDriver;

fn unreachable_listener() -> ConnectionOptions {
    ConnectionOptions::Oracle {
        proxy: None,
        proxy_secret: None,
        host: "127.0.0.1".into(),
        port: 1,
        service: OracleService::ServiceName("FREEPDB1".into()),
        user: "choscor".into(),
        password: Some(Secret::new("unused")),
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls: TlsMode::Disable,
        root_certificate: None,
        tls_identity: None,
        ssh: None,
    }
}

#[tokio::test]
async fn a_failed_connection_is_a_typed_error_with_or_without_instant_client() {
    let error = OracleDriver
        .connect(unreachable_listener())
        .await
        .err()
        .expect("no Oracle listener runs on port 1");
    match error.vendor_code.as_deref() {
        Some("DPI-1047") => {
            assert_eq!(error.kind, ErrorKind::InvalidInput);
            assert!(
                error
                    .message
                    .starts_with("ChoscorDB cannot load Oracle Instant Client")
            );
        }
        _ => assert_eq!(error.kind, ErrorKind::Connection, "{}", error.message),
    }
}

#[tokio::test]
async fn other_driver_options_and_file_trust_settings_are_rejected() {
    let error = OracleDriver
        .connect(ConnectionOptions::Sqlite {
            path: ":memory:".into(),
            read_only: false,
        })
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    let ConnectionOptions::Oracle {
        host,
        port,
        service,
        user,
        ..
    } = unreachable_listener()
    else {
        unreachable!()
    };
    let error = OracleDriver
        .connect(ConnectionOptions::Oracle {
            proxy: None,
            proxy_secret: None,
            host,
            port,
            service,
            user,
            password: None,
            ssh_secret: None,
            ssh_jump_secrets: Default::default(),
            ssh_private_key: None,
            ssh_jump_private_keys: Default::default(),
            tls: TlsMode::VerifyFull,
            root_certificate: Some("/tmp/root.pem".into()),
            tls_identity: None,
            ssh: None,
        })
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}

#[test]
fn the_driver_advertises_its_feature_set() {
    let driver = OracleDriver;
    assert_eq!(driver.id(), "oracle");
    let capabilities = driver.capabilities();
    assert!(capabilities.schemas && capabilities.transactions && capabilities.native_cancellation);
    assert!(capabilities.server_cursors && capabilities.explain_plans && capabilities.ddl);
    assert!(!capabilities.editable_results && !capabilities.multiple_result_sets);
    assert!(driver.structure_dialect().is_none());
}
