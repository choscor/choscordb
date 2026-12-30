use choscordb_driver_api::{ConnectionOptions, DatabaseDriver, ErrorKind, TlsMode};
use choscordb_driver_postgres::PostgresDriver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn without_password(port: u16) -> ConnectionOptions {
    ConnectionOptions::Postgres {
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        proxy: None,
        proxy_secret: None,
        host: "127.0.0.1".into(),
        port,
        database: "postgres".into(),
        user: "local".into(),
        password: None,
        ssh_secret: None,
        tls: TlsMode::Disable,
        tls_identity: None,
        root_certificate: None,
        ssh: None,
    }
}

#[tokio::test]
async fn a_server_that_wants_a_password_is_not_reported_as_another_product() {
    let requests: [&[u8]; 3] = [
        b"R\0\0\0\x08\0\0\0\x03",
        b"R\0\0\0\x0c\0\0\0\x05salt",
        b"R\0\0\0\x17\0\0\0\x0aSCRAM-SHA-256\0\0",
    ];
    for request in requests {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let length = socket.read_u32().await.unwrap();
            let mut startup = vec![0; length as usize - 4];
            socket.read_exact(&mut startup).await.unwrap();
            socket.write_all(request).await.unwrap();
            socket
        };
        let (result, _socket) =
            tokio::join!(PostgresDriver.connect(without_password(port)), server);
        let error = result.err().unwrap();
        assert_eq!(error.kind, ErrorKind::Authentication);
        assert_eq!(
            error.message,
            format!(
                "PostgreSQL at 127.0.0.1:{port} requires a password. Edit the connection and enter the password."
            )
        );
    }
}

#[tokio::test]
async fn direct_connection_accepts_server_trust_authentication_without_a_password() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let length = socket.read_u32().await.unwrap();
        let mut startup = vec![0; length as usize - 4];
        socket.read_exact(&mut startup).await.unwrap();
        socket
            .write_all(b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I")
            .await
            .unwrap();
        let mut termination = [0; 1];
        let read = socket.read(&mut termination).await.unwrap();
        assert!(read == 0 || termination == *b"X");
    });
    let mut connection = PostgresDriver
        .connect(without_password(port))
        .await
        .unwrap();
    connection.close().await.unwrap();
    server.await.unwrap();
}
