use choscordb_driver_api::*;

pub fn options() -> ConnectionOptions {
    let fixture = std::env::var("CHOSCORDB_TEST_ORACLE").expect(
        "CHOSCORDB_TEST_ORACLE must name a disposable fixture as user/password@host:port/service",
    );
    let (credentials, address) = fixture.split_once('@').expect("user/password@address");
    let (user, password) = credentials.split_once('/').expect("user/password");
    let (endpoint, service) = address.split_once('/').expect("host:port/service");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    ConnectionOptions::Oracle {
        proxy: None,
        proxy_secret: None,
        host: host.into(),
        port: port.parse().expect("fixture port"),
        service: OracleService::ServiceName(service.into()),
        user: user.into(),
        password: Some(Secret::new(password)),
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

pub const BUDGET: usize = 64 * 1024;

pub async fn rows(connection: &mut dyn Connection, sql: &str, auto_commit: bool) -> Vec<Row> {
    let mut cursor = connection
        .execute_bounded(
            sql,
            QueryOptions {
                auto_commit,
                ..Default::default()
            },
            BUDGET,
        )
        .await
        .unwrap_or_else(|error| panic!("{sql}: {}", error.message));
    let mut rows = Vec::new();
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::default(), BUDGET)
            .await
            .unwrap();
        assert!(page.estimated_bytes() <= BUDGET);
        rows.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    cursor.close().await.unwrap();
    rows
}

pub fn unique_table() -> String {
    format!(
        "choscor_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
            % 1_000_000_000
    )
}
