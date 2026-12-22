mod network_support;

use choscordb_driver_api::{ErrorKind, TlsMode, Value};
use network_support::{Target, manifest, rows};

const NAME: &str = "localhost";
const ADDRESS: &str = "127.0.0.1";
const PROTOCOL: &str = "SELECT SYS_CONTEXT('USERENV', 'NETWORK_PROTOCOL') FROM dual";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the Oracle server of scripts/integration/oracle_ssl.py"]
async fn oracle_modes_accept_and_reject_the_correct_servers() {
    let manifest = manifest();
    let trusted = std::env::var_os("CHOSCORDB_NETWORK_MATRIX_TRUSTED").is_some();
    let port = |name: &str| u16::try_from(manifest["ports"][name].as_u64().unwrap()).unwrap();
    let text = |name: &str| manifest[name].as_str().unwrap().to_owned();
    let mut failures = Vec::new();
    for (server, mode, host, expected) in [
        ("plain", TlsMode::Disable, NAME, Some("tcp")),
        ("plain", TlsMode::Prefer, NAME, Some("tcp")),
        ("plain", TlsMode::Require, NAME, None),
        ("plain", TlsMode::VerifyCa, NAME, None),
        ("plain", TlsMode::VerifyFull, NAME, None),
        ("ssl", TlsMode::Disable, NAME, None),
        ("ssl", TlsMode::Require, NAME, trusted.then_some("tcps")),
        ("ssl", TlsMode::VerifyCa, NAME, trusted.then_some("tcps")),
        ("ssl", TlsMode::VerifyCa, ADDRESS, trusted.then_some("tcps")),
        ("ssl", TlsMode::VerifyFull, NAME, trusted.then_some("tcps")),
        ("ssl", TlsMode::VerifyFull, ADDRESS, None),
        ("expired", TlsMode::Require, NAME, None),
        ("expired", TlsMode::VerifyCa, NAME, None),
        ("expired", TlsMode::VerifyFull, NAME, None),
    ] {
        let mut target = Target::unreachable("oracle", host, port(server));
        target.database = text("service");
        target.user = text("user");
        target.password = text("password");
        target.mode = mode.clone();
        let outcome = match target.connect().await {
            Ok(mut connection) => {
                let found = rows(&mut *connection, PROTOCOL).await.unwrap();
                connection.close().await.unwrap();
                match &found[0][0] {
                    Value::Text(protocol) => Ok(protocol.clone()),
                    other => panic!("{other:?}"),
                }
            }
            Err(error) => Err(error),
        };
        let passed = match (&outcome, expected) {
            (Ok(protocol), Some(expected)) => protocol == expected,
            (Err(error), None) => {
                let expected = if server == "ssl" && mode == TlsMode::Disable {
                    ErrorKind::Connection
                } else {
                    ErrorKind::Tls
                };
                error.kind == expected
            }
            _ => false,
        };
        let line = format!(
            "oracle, trusted={trusted}, {server}, {mode:?}, {host}: {}",
            match outcome {
                Ok(protocol) => format!("connected over {protocol}"),
                Err(error) => format!("{:?}: {}", error.kind, error.message),
            }
        );
        println!("{} {line}", if passed { "ok  " } else { "FAIL" });
        if !passed {
            failures.push(line);
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
