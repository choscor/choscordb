use choscordb_driver_api::{ErrorKind, Secret, TlsIdentity, TlsMode};
use choscordb_tls_material::{
    TlsPolicy, TrustedRoots, client_identity, root_certificates, ssl_unavailable,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const FIXTURE_COMMANDS: [&str; 8] = [
    "req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=fixture-rsa -keyout rsa-pkcs8.key -out rsa.crt",
    "req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 -subj /CN=fixture-ec -keyout ec-pkcs8.key -out ec.crt",
    "rsa -traditional -in rsa-pkcs8.key -out rsa-pkcs1.key",
    "rsa -traditional -aes128 -passout pass:fixture -in rsa-pkcs8.key -out rsa-legacy.key",
    "pkcs8 -topk8 -v2 aes-256-cbc -passout pass:fixture -in rsa-pkcs8.key -out rsa-encrypted.key",
    "pkcs8 -topk8 -nocrypt -outform DER -in rsa-pkcs8.key -out rsa-pkcs8.der",
    "ec -in ec-pkcs8.key -out ec-sec1.key",
    "pkcs12 -export -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -passout pass:fixture -inkey rsa-pkcs8.key -in rsa.crt -out rsa.p12",
];

fn fixture(name: &str) -> PathBuf {
    static DIRECTORY: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIRECTORY.get_or_init(create_fixtures).path().join(name)
}

fn create_fixtures() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let run = |arguments: &str| {
        Command::new("openssl")
            .args(arguments.split(' '))
            .current_dir(directory.path())
            .output()
            .expect("the openssl command makes the test keys")
    };
    for arguments in FIXTURE_COMMANDS {
        let mut output = run(arguments);
        if !output.status.success() && arguments.contains("-traditional ") {
            output = run(&arguments.replace("-traditional ", ""));
        }
        assert!(output.status.success(), "openssl {arguments}: {output:?}");
    }
    join_files(
        directory.path(),
        &["ec.crt", "ec-pkcs8.key"],
        "ec-combined.pem",
    );
    join_files(directory.path(), &["rsa.crt", "ec.crt"], "bundle.pem");
    directory
}

fn join_files(directory: &Path, parts: &[&str], name: &str) {
    let text: String = parts
        .iter()
        .map(|part| fs::read_to_string(directory.join(part)).unwrap())
        .collect();
    fs::write(directory.join(name), text).unwrap();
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
    for (index, (certificate, key, password)) in [
        ("rsa.crt", Some("rsa-pkcs8.key"), None),
        ("rsa.crt", Some("rsa-pkcs1.key"), None),
        ("rsa.crt", Some("rsa-pkcs8.der"), None),
        ("rsa.crt", Some("rsa-encrypted.key"), Some("fixture")),
        ("ec.crt", Some("ec-pkcs8.key"), None),
        ("ec.crt", Some("ec-sec1.key"), None),
        ("ec-combined.pem", None, None),
        ("rsa.p12", None, Some("fixture")),
    ]
    .into_iter()
    .enumerate()
    {
        let loaded = client_identity(&identity(certificate, key, password))
            .unwrap_or_else(|error| panic!("case {index}: {}", error.message));
        native_tls::Identity::from_pkcs12(&loaded.archive, loaded.password.expose())
            .unwrap_or_else(|error| panic!("case {index}: {error}"));
    }
}

#[test]
fn an_unusable_key_gives_a_typed_error_that_names_the_fix() {
    let key = |key, password| failure(&identity("rsa.crt", Some(key), password));
    assert!(key("rsa-encrypted.key", None).contains("Enter the key password"));
    assert!(key("rsa-encrypted.key", Some("wrong")).contains("Check the key password"));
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
    let explain = |mode, roots, detail: &str| {
        let error = TlsPolicy { mode, roots }.handshake_failure(detail);
        assert_eq!(error.kind, ErrorKind::Tls);
        error.message
    };
    let untrusted = "certificate verify failed (self-signed certificate)";
    assert!(
        explain(
            TlsMode::VerifyCa,
            TrustedRoots::SystemUntilFileChosen,
            untrusted
        )
        .contains("Choose its CA file")
    );
    assert!(
        explain(TlsMode::VerifyCa, TrustedRoots::ChosenFile, untrusted).contains("did not sign")
    );
    assert!(
        explain(
            TlsMode::VerifyFull,
            TrustedRoots::ChosenFile,
            "certificate verify failed (hostname mismatch)"
        )
        .contains("does not match the host name")
    );
    assert!(
        explain(
            TlsMode::VerifyFull,
            TrustedRoots::ChosenFile,
            "certificate verify failed (certificate has expired)"
        )
        .contains("expired")
    );
    assert_eq!(
        explain(
            TlsMode::Require,
            TrustedRoots::SystemOnly,
            "handshake failure"
        ),
        "Could not open the SSL connection: handshake failure"
    );
    assert!(
        explain(TlsMode::VerifyFull, TrustedRoots::SystemOnly, untrusted)
            .contains("Add its authority to the system certificates")
    );
    assert_eq!(
        explain(
            TlsMode::VerifyFull,
            TrustedRoots::SystemOnly,
            "certificate verify failed (hostname mismatch)"
        ),
        "The server certificate does not match the host name. Check the host."
    );
    assert!(ssl_unavailable().message.contains("does not support SSL"));
}
