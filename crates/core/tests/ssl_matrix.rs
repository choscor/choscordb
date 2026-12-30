mod network_support;

use choscordb_driver_api::{ErrorKind, Result, TlsMode, Value};
use network_support::{ClientFiles, Target, manifest, proxy::FaultProxy, rows};
use std::path::PathBuf;

const MODES: [TlsMode; 5] = [
    TlsMode::Disable,
    TlsMode::Prefer,
    TlsMode::Require,
    TlsMode::VerifyCa,
    TlsMode::VerifyFull,
];
const NAME: &str = "localhost";
const ADDRESS: &str = "127.0.0.1";
const NO_SSL: &str = "does not support SSL";
const WRONG_NAME: &str = "does not match the host name";
const EXPIRED: &str = "expired";
const UNTRUSTED: &str = "not signed by a trusted authority";
const WRONG_CA: &str = "CA file did not sign";

enum Expected {
    Encrypted,
    Plain,
    Fails(ErrorKind, &'static str),
}
use Expected::{Encrypted, Fails, Plain};

struct Matrix {
    manifest: serde_json::Value,
    name: String,
    failures: Vec<String>,
}

impl Matrix {
    fn product(&self) -> &serde_json::Value {
        &self.manifest["products"][&self.name]
    }

    fn text(&self, key: &str) -> String {
        self.product()[key].as_str().unwrap().into()
    }

    fn flag(&self, key: &str) -> bool {
        self.product()[key].as_bool().unwrap()
    }

    fn file(&self, key: &str) -> PathBuf {
        self.manifest["certificates"][key].as_str().unwrap().into()
    }

    fn port(&self, server: &str) -> Option<u16> {
        self.product()["ports"][server]
            .as_u64()
            .map(|port| port.try_into().unwrap())
    }

    fn target(&self, server: &str, mode: TlsMode, host: &str, ca: Option<&str>) -> Target {
        Target {
            driver: self.text("driver"),
            host: host.into(),
            port: self.port(server).unwrap(),
            database: self.text("database"),
            user: self.text("user"),
            password: self.text("password"),
            mode,
            ca: ca.map(|name| self.file(name)),
            client: None,
            ssh: None,
        }
    }

    async fn encrypted(&self, target: &Target) -> Result<Option<bool>> {
        let mut connection = target.connect().await?;
        let sql = self.text("encrypted_sql");
        let encrypted = if sql.is_empty() {
            None
        } else {
            let rows = rows(&mut *connection, &sql).await?;
            Some(match rows.first().and_then(|row| row.last()) {
                Some(Value::Bool(encrypted)) => *encrypted,
                Some(Value::Text(value)) => !value.is_empty() && value != "FALSE",
                other => panic!("{}: unexpected SSL state {other:?}", self.name),
            })
        };
        connection.close().await?;
        Ok(encrypted)
    }

    async fn check(&mut self, case: &str, mut target: Target, expected: Expected) {
        let proxy = FaultProxy::start(target.port).await;
        target.port = proxy.port();
        let outcome = self.encrypted(&target).await;
        let shown = match &outcome {
            Ok(Some(true)) => "encrypted".into(),
            Ok(Some(false)) => "not encrypted".into(),
            Ok(None) => "connected".into(),
            Err(error) => format!("{:?}: {}", error.kind, error.message),
        };
        let as_expected = match (&expected, &outcome) {
            (Encrypted, Ok(encrypted)) => *encrypted != Some(false),
            (Plain, Ok(encrypted)) => *encrypted != Some(true),
            (Fails(kind, text), Err(error)) => error.kind == *kind && error.message.contains(text),
            _ => false,
        };
        let secure = self.flag("login_always_encrypted")
            || !matches!(target.mode, TlsMode::Disable | TlsMode::Prefer);
        let clear = proxy.sent_in_clear(&target.user);
        let leaked = secure && clear;
        let blind = !secure && target.mode == TlsMode::Disable && outcome.is_ok() && !clear;
        let verdict = if as_expected && !leaked && !blind {
            "ok"
        } else {
            "FAILED"
        };
        let line = format!(
            "{:<12} {case:<34} {:<10} {verdict:<6} {shown}{}",
            self.name,
            format!("{:?}", target.mode),
            if leaked {
                " (the user name was sent without encryption)"
            } else {
                ""
            }
        );
        println!("{line}");
        if verdict != "ok" {
            self.failures.push(line);
        }
    }

    fn without_ssl(&self) -> Expected {
        match self.name.as_str() {
            _ if !self.flag("requires_ssl") => Plain,
            "cockroachdb" => Fails(ErrorKind::Connection, "SSL connection required"),
            "clickhouse" | "mongodb" | "redis" | "valkey" | "cassandra" | "scylladb"
            | "influxdb" | "elasticsearch" => Fails(ErrorKind::Connection, "turn on Use SSL"),
            _ => Fails(ErrorKind::Authentication, "no encryption"),
        }
    }

    async fn trusted_server(&mut self) {
        for mode in MODES {
            let expected = match mode {
                TlsMode::Disable => self.without_ssl(),
                _ => Encrypted,
            };
            self.check(
                "trusted certificate",
                self.target("ssl", mode, NAME, Some("ca")),
                expected,
            )
            .await;
        }
        self.check(
            "no CA file",
            self.target("ssl", TlsMode::Require, NAME, None),
            Encrypted,
        )
        .await;
        for mode in [TlsMode::VerifyCa, TlsMode::VerifyFull] {
            self.check(
                "no CA file",
                self.target("ssl", mode.clone(), NAME, None),
                Fails(ErrorKind::Tls, UNTRUSTED),
            )
            .await;
            self.check(
                "wrong CA file",
                self.target("ssl", mode, NAME, Some("other_ca")),
                Fails(ErrorKind::Tls, WRONG_CA),
            )
            .await;
        }
        for mode in [TlsMode::Require, TlsMode::VerifyCa, TlsMode::VerifyFull] {
            let named = self.flag("certificate_names_address");
            let expected = if mode == TlsMode::VerifyFull && !named {
                Fails(ErrorKind::Tls, WRONG_NAME)
            } else {
                Encrypted
            };
            let case = if named {
                "IP address in certificate"
            } else {
                "wrong host name"
            };
            self.check(
                case,
                self.target("ssl", mode, ADDRESS, Some("ca")),
                expected,
            )
            .await;
        }
    }

    async fn expired_server(&mut self) {
        for mode in MODES {
            let expected = match mode {
                TlsMode::Disable => self.without_ssl(),
                TlsMode::Prefer | TlsMode::Require => Encrypted,
                _ => Fails(ErrorKind::Tls, EXPIRED),
            };
            self.check(
                "expired certificate",
                self.target("expired", mode, NAME, Some("ca")),
                expected,
            )
            .await;
        }
    }

    async fn server_without_ssl(&mut self) {
        for mode in MODES {
            let expected = match mode {
                TlsMode::Disable | TlsMode::Prefer => Plain,
                _ => Fails(ErrorKind::Tls, NO_SSL),
            };
            self.check(
                "server without SSL",
                self.target("plain", mode, NAME, Some("ca")),
                expected,
            )
            .await;
        }
    }

    async fn client_certificates(&mut self) {
        let password = self.manifest["certificates"]["client_key_password"]
            .as_str()
            .unwrap()
            .to_owned();
        for (case, files, password, expected) in [
            (
                "no client certificate",
                None,
                None,
                Fails(ErrorKind::Authentication, ""),
            ),
            (
                "client certificate",
                Some(("client_certificate", "client_key")),
                None,
                Encrypted,
            ),
            (
                "encrypted client key",
                Some(("client_certificate", "client_encrypted_key")),
                Some(password.as_str()),
                Encrypted,
            ),
            (
                "encrypted client key, no password",
                Some(("client_certificate", "client_encrypted_key")),
                None,
                Fails(ErrorKind::Tls, "Enter the key password"),
            ),
            (
                "encrypted client key, wrong one",
                Some(("client_certificate", "client_encrypted_key")),
                Some("wrong"),
                Fails(ErrorKind::Tls, "Check the key password"),
            ),
            (
                "key of another certificate",
                Some(("client_certificate", "other_client_key")),
                None,
                Fails(ErrorKind::Tls, "does not belong to the client certificate"),
            ),
            (
                "certificate from another CA",
                Some(("other_client_certificate", "other_client_key")),
                None,
                Fails(ErrorKind::Tls, "did not accept the client certificate"),
            ),
        ] {
            let mut target = self.target("ssl", TlsMode::VerifyFull, NAME, Some("ca"));
            target.user = self.text("certificate_user");
            target.client = files.map(|(certificate, key)| ClientFiles {
                certificate: self.file(certificate),
                key: self.file(key),
                password: password.map(Into::into),
            });
            self.check(case, target, expected).await;
        }
    }

    async fn system_trust(&mut self) {
        let trusted = std::env::var_os("CHOSCORDB_NETWORK_MATRIX_TRUSTED").is_some();
        for (server, mode, host, expected) in [
            ("ssl", TlsMode::Prefer, NAME, Plain),
            ("ssl", TlsMode::Require, NAME, Encrypted),
            ("ssl", TlsMode::Require, ADDRESS, Encrypted),
            (
                "ssl",
                TlsMode::VerifyFull,
                NAME,
                if trusted {
                    Encrypted
                } else {
                    Fails(ErrorKind::Tls, UNTRUSTED)
                },
            ),
            (
                "ssl",
                TlsMode::VerifyFull,
                ADDRESS,
                Fails(
                    ErrorKind::Tls,
                    if trusted { WRONG_NAME } else { "certificate" },
                ),
            ),
            ("expired", TlsMode::Require, NAME, Encrypted),
            (
                "expired",
                TlsMode::VerifyFull,
                NAME,
                Fails(
                    ErrorKind::Tls,
                    if trusted { EXPIRED } else { "certificate" },
                ),
            ),
        ] {
            let case = format!(
                "{} certificate, {}, {host}",
                if server == "ssl" { "valid" } else { server },
                if trusted { "trusted" } else { "untrusted" }
            );
            self.check(&case, self.target(server, mode, host, None), expected)
                .await;
        }
    }
}

async fn run(system_trust: bool) {
    let manifest = manifest();
    let mut failures = Vec::new();
    for (name, product) in manifest["products"].as_object().unwrap() {
        if product["system_trust"].as_bool().unwrap() != system_trust {
            continue;
        }
        let mut matrix = Matrix {
            manifest: manifest.clone(),
            name: name.clone(),
            failures: Vec::new(),
        };
        if system_trust {
            matrix.system_trust().await;
        } else {
            matrix.trusted_server().await;
            if matrix.port("expired").is_some() {
                matrix.expired_server().await;
            }
            if matrix.port("plain").is_some() {
                matrix.server_without_ssl().await;
            }
            if matrix.flag("client_certificates") {
                matrix.client_certificates().await;
            }
        }
        failures.append(&mut matrix.failures);
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the servers of scripts/integration/network_matrix.py"]
async fn each_mode_accepts_and_rejects_the_correct_servers() {
    run(false).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the servers of scripts/integration/network_matrix.py"]
async fn system_trust_modes_accept_and_reject_the_correct_servers() {
    run(true).await;
}
