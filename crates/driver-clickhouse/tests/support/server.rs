#![allow(
    dead_code,
    reason = "each test binary uses a part of the fixture helpers"
)]
use choscordb_driver_api::*;
use choscordb_driver_clickhouse::ClickHouseDriver;

pub const BUDGET: usize = 64 * 1024;

pub fn options() -> ConnectionOptions {
    options_with(TlsMode::Prefer, None)
}

pub fn options_with(mode: TlsMode, secret: Option<&str>) -> ConnectionOptions {
    let fixture = std::env::var("CHOSCORDB_TEST_CLICKHOUSE").expect(
        "CHOSCORDB_TEST_CLICKHOUSE must name a disposable fixture as user/password@host:port/database",
    );
    let (credentials, address) = fixture.split_once('@').expect("user/password@address");
    let (account, credential) = credentials.split_once('/').expect("user/password");
    let (endpoint, catalog) = address.split_once('/').expect("host:port/database");
    let (server, number) = endpoint.rsplit_once(':').expect("host:port");
    ConnectionOptions::ClickHouse {
        proxy: None,
        proxy_secret: None,
        host: server.into(),
        port: number.parse().expect("fixture port"),
        database: catalog.into(),
        user: account.into(),
        password: Some(Secret::new(secret.unwrap_or(credential))),
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls: mode,
        root_certificate: None,
        tls_identity: None,
        ssh: None,
    }
}

pub async fn connect() -> Box<dyn Connection> {
    ClickHouseDriver.connect(options()).await.unwrap()
}

pub async fn drain(cursor: &mut dyn ResultCursor) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::default(), BUDGET)
            .await?;
        assert!(page.estimated_bytes() <= BUDGET);
        rows.extend(page.rows);
        if !page.has_more {
            return Ok(rows);
        }
    }
}

pub async fn rows(connection: &mut dyn Connection, sql: &str) -> Vec<Row> {
    let mut cursor = connection
        .execute_bounded(sql, QueryOptions::default(), BUDGET)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {}", error.message));
    let rows = drain(&mut *cursor)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {}", error.message));
    cursor.close().await.unwrap();
    rows
}

pub async fn failure(connection: &mut dyn Connection, sql: &str) -> DriverError {
    match connection
        .execute_bounded(sql, QueryOptions::default(), BUDGET)
        .await
    {
        Err(error) => error,
        Ok(mut cursor) => loop {
            if let Err(error) = drain(&mut *cursor).await {
                return error;
            }
            match cursor.next_result_set().await {
                Err(error) => return error,
                Ok(more) => assert!(more, "{sql}: the statement must fail"),
            }
        },
    }
}

pub fn unique(prefix: &str) -> String {
    format!(
        "{prefix}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
            % 1_000_000_000
    )
}

pub fn text(value: &str) -> Value {
    Value::Text(value.into())
}
