#![cfg(target_os = "linux")]
mod network_support;

use choscordb_driver_api::{ErrorKind, TlsMode};
use network_support::Target;
use openssl::{
    asn1::Asn1Time,
    bn::BigNum,
    hash::MessageDigest,
    pkey::{PKey, Private},
    rsa::Rsa,
    x509::{
        X509, X509NameBuilder,
        extension::{BasicConstraints, SubjectAlternativeName},
    },
};
use std::sync::Arc;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};

struct Authority {
    certificate: X509,
    key: PKey<Private>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Login {
    Encrypted,
    Clear,
    Withheld,
}

fn certificate(name: &str, days: (i64, i64), issuer: Option<&Authority>) -> Authority {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut subject = X509NameBuilder::new().unwrap();
    subject.append_entry_by_text("CN", name).unwrap();
    let subject = subject.build();
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    let day = |offset: i64| Asn1Time::from_unix(now + offset * 86_400).unwrap();
    let mut builder = X509::builder().unwrap();
    builder.set_version(2).unwrap();
    builder
        .set_serial_number(&BigNum::from_u32(1).unwrap().to_asn1_integer().unwrap())
        .unwrap();
    builder.set_subject_name(&subject).unwrap();
    builder.set_pubkey(&key).unwrap();
    builder.set_not_before(&day(days.0)).unwrap();
    builder.set_not_after(&day(days.1)).unwrap();
    match issuer {
        Some(issuer) => {
            builder
                .set_issuer_name(issuer.certificate.subject_name())
                .unwrap();
            let names = SubjectAlternativeName::new()
                .dns(name)
                .build(&builder.x509v3_context(Some(&issuer.certificate), None))
                .unwrap();
            builder.append_extension(names).unwrap();
            builder.sign(&issuer.key, MessageDigest::sha256()).unwrap();
        }
        None => {
            builder.set_issuer_name(&subject).unwrap();
            builder
                .append_extension(BasicConstraints::new().critical().ca().build().unwrap())
                .unwrap();
            builder.sign(&key, MessageDigest::sha256()).unwrap();
        }
    }
    Authority {
        certificate: builder.build(),
        key,
    }
}

fn acceptor(server: &Authority) -> tokio_native_tls::TlsAcceptor {
    let identity = native_tls::Identity::from_pkcs8(
        &server.certificate.to_pem().unwrap(),
        &server.key.private_key_to_pem_pkcs8().unwrap(),
    )
    .unwrap();
    native_tls::TlsAcceptor::new(identity).unwrap().into()
}

async fn mysql_packet(stream: &mut (impl AsyncWrite + Unpin), sequence: u8, body: &[u8]) {
    let length = u32::try_from(body.len()).unwrap().to_le_bytes();
    let mut packet = vec![length[0], length[1], length[2], sequence];
    packet.extend_from_slice(body);
    stream.write_all(&packet).await.unwrap();
}

fn mysql_greeting(tls: bool) -> Vec<u8> {
    const BASE: u32 = 0x0008_8201;
    const TLS: u32 = 0x0000_0800;
    let capabilities = (BASE | if tls { TLS } else { 0 }).to_le_bytes();
    let mut body = vec![10];
    body.extend_from_slice(b"8.4.0\0");
    body.extend_from_slice(&[1, 0, 0, 0]);
    body.extend_from_slice(b"12345678\0");
    body.extend_from_slice(&capabilities[..2]);
    body.extend_from_slice(&[45, 2, 0]);
    body.extend_from_slice(&capabilities[2..]);
    body.push(21);
    body.extend_from_slice(&[0; 10]);
    body.extend_from_slice(b"123456789012\0mysql_native_password\0");
    body
}

async fn login_arrives(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    mysql: bool,
    sequence: u8,
) -> bool {
    let mut login = [0; 1024];
    if !matches!(stream.read(&mut login).await, Ok(read) if read > 0) {
        return false;
    }
    if mysql {
        mysql_packet(stream, sequence, b"\xff\x15\x04#28000Access denied").await;
    } else {
        stream
            .write_all(b"E\0\0\0\x22SFATAL\0C28P01\0Mrefused login\0\0")
            .await
            .unwrap();
    }
    true
}

async fn serve(
    mut stream: TcpStream,
    mysql: bool,
    tls: Option<tokio_native_tls::TlsAcceptor>,
) -> Login {
    let wants_tls = if mysql {
        mysql_packet(&mut stream, 0, &mysql_greeting(tls.is_some())).await;
        let mut header = [0; 8];
        if stream.peek(&mut header).await.unwrap_or(0) == 0 {
            return Login::Withheld;
        }
        let wants_tls = header[5] & 0x08 != 0;
        if wants_tls {
            let mut request = [0; 36];
            stream.read_exact(&mut request).await.unwrap();
        }
        wants_tls
    } else {
        let mut request = [0; 8];
        stream.peek(&mut request).await.unwrap();
        let wants_tls = request == [0, 0, 0, 8, 4, 210, 22, 47];
        if wants_tls {
            stream.read_exact(&mut request).await.unwrap();
            stream
                .write_all(if tls.is_some() { b"S" } else { b"N" })
                .await
                .unwrap();
        }
        wants_tls
    };
    match tls.filter(|_| wants_tls) {
        Some(tls) => match tls.accept(stream).await {
            Ok(mut stream) => {
                if login_arrives(&mut stream, mysql, 3).await {
                    Login::Encrypted
                } else {
                    Login::Withheld
                }
            }
            Err(_) => Login::Withheld,
        },
        None if login_arrives(&mut stream, mysql, 2).await => Login::Clear,
        None => Login::Withheld,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_login_leaves_only_over_the_connection_that_the_mode_permits() {
    let authority = certificate("trusted authority", (-1, 30), None);
    let other = certificate("other authority", (-1, 30), None);
    let directory = tempfile::tempdir().unwrap();
    let ca = directory.path().join("ca.pem");
    std::fs::write(&ca, authority.certificate.to_pem().unwrap()).unwrap();
    use Login::{Clear, Encrypted, Withheld};
    let servers = [
        (
            "trusted",
            Some(certificate("localhost", (-1, 30), Some(&authority))),
            [Clear, Encrypted, Encrypted, Encrypted, Encrypted],
        ),
        (
            "wrong host name",
            Some(certificate("other.invalid", (-1, 30), Some(&authority))),
            [Clear, Encrypted, Encrypted, Encrypted, Withheld],
        ),
        (
            "unknown authority",
            Some(certificate("localhost", (-1, 30), Some(&other))),
            [Clear, Encrypted, Encrypted, Withheld, Withheld],
        ),
        (
            "expired",
            Some(certificate("localhost", (-30, -1), Some(&authority))),
            [Clear, Encrypted, Encrypted, Withheld, Withheld],
        ),
        ("no SSL", None, [Clear, Clear, Withheld, Withheld, Withheld]),
    ];
    let modes = [
        TlsMode::Disable,
        TlsMode::Prefer,
        TlsMode::Require,
        TlsMode::VerifyCa,
        TlsMode::VerifyFull,
    ];
    for driver in ["postgres", "mysql", "mariadb"] {
        for (name, server, expected) in &servers {
            for (mode, expected) in modes.iter().zip(expected) {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let port = listener.local_addr().unwrap().port();
                let tls = server.as_ref().map(acceptor);
                let logins = Arc::new(Mutex::new(Vec::new()));
                let seen = logins.clone();
                let serving = tokio::spawn(async move {
                    while let Ok((stream, _)) = listener.accept().await {
                        let login = serve(stream, driver != "postgres", tls.clone()).await;
                        seen.lock().await.push(login);
                    }
                });
                let mut target = Target::unreachable(driver, "localhost", port);
                target.mode = mode.clone();
                target.ca =
                    matches!(mode, TlsMode::VerifyCa | TlsMode::VerifyFull).then(|| ca.clone());
                let error = target.connect().await.err().expect("no server signs in");
                let case = format!("{driver}, {name}, {mode:?}: {}", error.message);
                let refusal = if *expected == Withheld {
                    ErrorKind::Tls
                } else {
                    ErrorKind::Authentication
                };
                assert_eq!(error.kind, refusal, "{case}");
                let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
                while !logins.lock().await.contains(expected) {
                    assert!(tokio::time::Instant::now() < deadline, "{case}");
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
                let logins = logins.lock().await;
                assert!(
                    logins
                        .iter()
                        .all(|login| [*expected, Withheld].contains(login)),
                    "{case}: {logins:?}"
                );
                serving.abort();
            }
        }
    }
}
