#![cfg(unix)]
use choscordb_driver_api::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
};

const KEXINIT: u8 = 20;
const KEX_REPLY: u8 = 31;
const PUBLIC_POINT: [u8; 32] = [
    0xd7, 0x5a, 0x98, 0x01, 0x82, 0xb1, 0x0a, 0xb7, 0xd5, 0x4b, 0xfe, 0xd3, 0xc9, 0x64, 0x07, 0x3a,
    0x0e, 0xe1, 0x72, 0xf3, 0xda, 0xa6, 0x23, 0x25, 0xaf, 0x02, 0x1a, 0x68, 0xf7, 0x07, 0x51, 0x1a,
];
const PUBLIC_KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAINdamAGCsQq31Uv+08lkBzoO4XLz2qYjJa8CGmj3B1Ea";
const FINGERPRINT: &str = "SHA256:bbXpuKG6zhzdmnxq256TlqzFBzRl2f6OOg722cYNbU8";

fn string(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&u32::try_from(value.len()).unwrap().to_be_bytes());
    out.extend_from_slice(value);
}

fn send(stream: &mut TcpStream, payload: &[u8]) -> std::io::Result<()> {
    let padding = 4 + (8 - (payload.len() + 5 + 4) % 8) % 8;
    let length = u32::try_from(payload.len() + 1 + padding).unwrap();
    let mut packet = length.to_be_bytes().to_vec();
    packet.push(u8::try_from(padding).unwrap());
    packet.extend_from_slice(payload);
    packet.resize(packet.len() + padding, 0);
    stream.write_all(&packet)
}

fn receive(stream: &mut TcpStream) -> std::io::Result<()> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let mut packet = vec![0; u32::from_be_bytes(length) as usize];
    stream.read_exact(&mut packet)
}

fn offer_host_key(mut stream: TcpStream, public_key: &[u8]) -> std::io::Result<()> {
    stream.write_all(b"SSH-2.0-Fixture\r\n")?;
    let mut byte = [0];
    while byte != *b"\n" {
        stream.read_exact(&mut byte)?;
    }
    let mut offer = vec![KEXINIT];
    offer.extend_from_slice(&[7; 16]);
    for algorithms in [
        "curve25519-sha256",
        "ssh-ed25519",
        "aes128-ctr",
        "aes128-ctr",
        "hmac-sha2-256",
        "hmac-sha2-256",
        "none",
        "none",
        "",
        "",
    ] {
        string(&mut offer, algorithms.as_bytes());
    }
    offer.extend_from_slice(&[0; 5]);
    send(&mut stream, &offer)?;
    receive(&mut stream)?;
    receive(&mut stream)?;
    let mut reply = vec![KEX_REPLY];
    string(&mut reply, public_key);
    string(&mut reply, &[9; 32]);
    string(&mut reply, b"unsigned");
    send(&mut stream, &reply)?;
    receive(&mut stream)
}

#[tokio::test]
async fn inspection_shows_the_key_and_the_fingerprint_that_the_server_offers() {
    let directory = tempfile::tempdir().unwrap();
    let mut offered = Vec::new();
    string(&mut offered, b"ssh-ed25519");
    string(&mut offered, &PUBLIC_POINT);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let offered = offered.clone();
            std::thread::spawn(move || offer_host_key(stream, &offered));
        }
    });
    let tunnel = SshTunnel {
        host: "127.0.0.1".into(),
        port,
        user: "tunnel".into(),
        authentication: SshAuthentication::PublicKey,
        identity_file: Some("unused".into()),
        identity_source: Default::default(),
        options: Box::new(SshOptions {
            known_hosts_file: Some(directory.path().join("known").to_str().unwrap().into()),
            connect_timeout_seconds: 10,
            ..Default::default()
        }),
    };
    let keys = inspect_ssh_host_keys(
        &tunnel,
        SshHostKeyTarget::Target,
        Default::default(),
        Default::default(),
    )
    .await
    .unwrap_or_else(|error| panic!("{}", error.message));
    let [key] = keys.as_slice() else {
        panic!("the server offers one key: {keys:?}");
    };
    assert_eq!(key.public_key, PUBLIC_KEY);
    assert_eq!(key.sha256, FINGERPRINT);
    assert_eq!((key.hostname.as_str(), key.port), ("127.0.0.1", port));
}
