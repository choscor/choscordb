#![cfg(unix)]
mod network_support;

use choscordb_driver_api::{
    ErrorKind, SshAuthentication, SshHostKeyTarget, SshOptions, SshTunnel, TlsMode,
    approve_ssh_host_key, inspect_ssh_host_keys,
};
use network_support::{
    Target, live_targets, manifest, ping,
    proxy::{FaultProxy, Link},
    rows,
};
use std::{path::Path, time::Duration};

struct Server {
    port: u16,
    user: String,
    identity: String,
    other_identity: String,
    host_key: String,
    other_host_key: String,
    ca: std::path::PathBuf,
}

impl Server {
    fn read(manifest: &serde_json::Value) -> Self {
        let text = |key: &str| manifest["ssh"][key].as_str().unwrap().to_owned();
        Self {
            port: u16::try_from(manifest["ssh"]["port"].as_u64().unwrap()).unwrap(),
            user: text("user"),
            identity: text("identity"),
            other_identity: text("other_identity"),
            host_key: text("host_key"),
            other_host_key: text("other_host_key"),
            ca: manifest["certificates"]["ca"].as_str().unwrap().into(),
        }
    }

    fn tunnel(&self, port: u16, known_hosts: &Path) -> SshTunnel {
        SshTunnel {
            host: "127.0.0.1".into(),
            port,
            user: self.user.clone(),
            authentication: SshAuthentication::PublicKey,
            identity_file: Some(self.identity.clone()),
            identity_source: Default::default(),
            options: Box::new(SshOptions {
                known_hosts_file: Some(known_hosts.to_str().unwrap().into()),
                connect_timeout_seconds: 5,
                ..Default::default()
            }),
        }
    }
}

fn trust(directory: &Path, port: u16, key: &str) -> std::path::PathBuf {
    let path = directory.join(format!("known_hosts_{port}"));
    std::fs::write(&path, format!("[127.0.0.1]:{port} {key}")).unwrap();
    path
}

async fn refused(target: &Target) -> (ErrorKind, String) {
    let error = target.connect().await.err().expect("SSH must refuse");
    println!("{:<10} {:?}: {}", target.driver, error.kind, error.message);
    (error.kind, error.message)
}

fn targets() -> (Server, Vec<Target>) {
    let manifest = manifest();
    let server = Server::read(&manifest);
    let mut targets: Vec<Target> = Vec::new();
    for (_, mut target) in live_targets(&manifest) {
        if targets.iter().any(|other| other.driver == target.driver) {
            continue;
        }
        if target.driver != "sqlserver" {
            target.host = "localhost".into();
            target.mode = TlsMode::VerifyFull;
            target.ca = Some(server.ca.clone());
        }
        targets.push(target);
    }
    (server, targets)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the servers of scripts/integration/network_matrix.py"]
async fn only_a_trusted_host_key_and_a_valid_key_open_a_tunnel() {
    let (server, targets) = targets();
    for mut target in targets {
        let directory = tempfile::tempdir().unwrap();
        let proxy = FaultProxy::start(server.port).await;
        let port = proxy.port();
        let unknown = directory.path().join("empty");
        std::fs::write(&unknown, "").unwrap();
        target.ssh = Some(server.tunnel(port, &unknown));
        let (kind, message) = refused(&target).await;
        assert_eq!(kind, ErrorKind::Connection);
        assert!(message.contains("not trusted yet"), "{message}");

        let changed = trust(directory.path(), port, &server.other_host_key);
        target.ssh = Some(server.tunnel(port, &changed));
        let (kind, message) = refused(&target).await;
        assert_eq!(kind, ErrorKind::Connection);
        assert!(
            message.contains("different from the trusted key"),
            "{message}"
        );

        let known = trust(directory.path(), port, &server.host_key);
        let mut stranger = server.tunnel(port, &known);
        stranger.identity_file = Some(server.other_identity.clone());
        target.ssh = Some(stranger);
        let (kind, message) = refused(&target).await;
        assert_eq!(kind, ErrorKind::SshAuthentication);
        assert!(message.contains("refused the SSH sign-in"), "{message}");

        target.ssh = Some(server.tunnel(port, &known));
        let mut connection = target
            .connect()
            .await
            .unwrap_or_else(|error| panic!("{}: {}", target.driver, error.message));
        assert_eq!(
            rows(&mut *connection, ping(&target.driver))
                .await
                .unwrap()
                .len(),
            1
        );

        proxy.set(Link::Reset);
        let lost = tokio::time::timeout(
            Duration::from_secs(10),
            rows(&mut *connection, ping(&target.driver)),
        )
        .await
        .expect("a dropped tunnel must not hang")
        .unwrap_err();
        assert_eq!(lost.kind, ErrorKind::Disconnected, "{}", lost.message);
        drop(connection);

        proxy.set(Link::Open);
        let mut again = target
            .connect()
            .await
            .unwrap_or_else(|error| panic!("{}: {}", target.driver, error.message));
        assert_eq!(
            rows(&mut *again, ping(&target.driver)).await.unwrap().len(),
            1
        );
        again.close().await.unwrap();

        let mut nobody = target.clone();
        nobody.port = 1;
        let (kind, message) = refused(&nobody).await;
        assert_eq!(kind, ErrorKind::Connection);
        assert!(message.contains("through SSH"), "{message}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the servers of scripts/integration/network_matrix.py"]
async fn an_inspected_and_approved_host_key_opens_a_tunnel() {
    let (server, targets) = targets();
    let directory = tempfile::tempdir().unwrap();
    let known_hosts = directory.path().join("known_hosts");
    let tunnel = server.tunnel(server.port, &known_hosts);
    let candidates = inspect_ssh_host_keys(
        &tunnel,
        SshHostKeyTarget::Target,
        Default::default(),
        Default::default(),
    )
    .await
    .unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("the server has one host key: {candidates:?}");
    };
    assert!(server.host_key.contains(&candidate.public_key));
    approve_ssh_host_key(candidate, &candidate.sha256, &known_hosts)
        .await
        .unwrap();
    let mut target = targets.into_iter().next().unwrap();
    target.ssh = Some(tunnel);
    let mut connection = target
        .connect()
        .await
        .unwrap_or_else(|error| panic!("{}", error.message));
    connection.close().await.unwrap();
}
