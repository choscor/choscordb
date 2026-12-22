use choscordb_driver_api::{ErrorKind, Secret, TlsIdentity, TlsMode};
use choscordb_tls_material::{TlsPolicy, client_identity, root_certificates, ssl_unavailable};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn identity(certificate: &str, key: Option<&str>, password: Option<&str>) -> TlsIdentity {
    TlsIdentity {
        path: fixture(certificate),
        key_path: key.map(fixture),
        password: password.map(Secret::new),
    }
}

fn failure(identity: &TlsIdentity) -> String {
    let error = client_identity(identity).err().expect("invalid identity");
    assert_eq!(error.kind, ErrorKind::Tls);
    error.message
}

#[test]
fn each_key_format_makes_an_identity_that_the_platform_accepts() {
    for (certificate, key, password) in [
        ("rsa.crt", Some("rsa-pkcs8.key"), None),
        ("rsa.crt", Some("rsa-pkcs1.key"), None),
        ("rsa.crt", Some("rsa-pkcs8.der"), None),
        ("rsa.crt", Some("rsa-encrypted.key"), Some("fixture")),
        ("ec.crt", Some("ec-pkcs8.key"), None),
        ("ec.crt", Some("ec-sec1.key"), None),
        ("ec-combined.pem", None, None),
        ("rsa.p12", None, Some("fixture")),
    ] {
        let name = format!("{certificate} {key:?}");
        let loaded = client_identity(&identity(certificate, key, password))
            .unwrap_or_else(|error| panic!("{name}: {}", error.message));
        native_tls::Identity::from_pkcs12(&loaded.archive, loaded.password.expose())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
    }
}

#[test]
fn an_unusable_key_gives_a_typed_error_that_names_the_fix() {
    let key = |key, password| failure(&identity("rsa.crt", Some(key), password));
    assert!(key("rsa-encrypted.key", None).contains("key password"));
    assert!(key("rsa-encrypted.key", Some("wrong")).contains("key password"));
    assert!(key("rsa-legacy.key", Some("fixture")).contains("openssl pkcs8 -topk8"));
    assert!(key("rsa.crt", None).contains("Choose the client key file"));
    assert!(key("missing.key", None).contains("Cannot read the client key file"));
    assert!(failure(&identity("rsa.crt", None, None)).contains("Choose the client key file"));
    assert!(
        failure(&identity("rsa-pkcs8.key", Some("rsa-pkcs8.key"), None))
            .contains("valid certificate")
    );
}

#[test]
fn a_ca_file_gives_every_certificate_and_rejects_other_content() {
    assert_eq!(root_certificates(&fixture("rsa.crt")).unwrap().len(), 1);
    assert_eq!(root_certificates(&fixture("bundle.pem")).unwrap().len(), 2);
    for name in ["rsa-pkcs8.key", "rsa-pkcs8.der"] {
        let error = root_certificates(&fixture(name)).unwrap_err();
        assert!(error.message.contains("valid certificate"), "{name}");
    }
    let large = tempfile::NamedTempFile::new().unwrap();
    large.as_file().set_len(1024 * 1024 + 1).unwrap();
    assert_eq!(
        root_certificates(large.path()).unwrap_err().kind,
        ErrorKind::ResourceLimit
    );
}

#[test]
fn a_failed_handshake_names_its_cause_and_the_fix() {
    let explain = |mode, custom_roots, detail: &str| {
        let error = TlsPolicy { mode, custom_roots }.handshake_failure(detail);
        assert_eq!(error.kind, ErrorKind::Tls);
        error.message
    };
    let untrusted = "certificate verify failed (self-signed certificate)";
    assert!(explain(TlsMode::VerifyCa, false, untrusted).contains("Choose its CA file"));
    assert!(explain(TlsMode::VerifyCa, true, untrusted).contains("did not sign"));
    assert!(
        explain(
            TlsMode::VerifyFull,
            true,
            "certificate verify failed (hostname mismatch)"
        )
        .contains("does not match the host name")
    );
    assert!(
        explain(
            TlsMode::VerifyFull,
            true,
            "certificate verify failed (certificate has expired)"
        )
        .contains("expired")
    );
    assert_eq!(
        explain(TlsMode::Require, false, "handshake failure"),
        "Could not open the SSL connection: handshake failure"
    );
    assert!(ssl_unavailable().message.contains("does not support SSL"));
}
