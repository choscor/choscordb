#![allow(
    dead_code,
    reason = "each test binary uses a part of the fixture helpers"
)]
use choscordb_driver_api::*;
use choscordb_driver_mongodb::MongoDbDriver;

pub const BUDGET: usize = 64 * 1024;

pub struct Fixture {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    pub tls: TlsMode,
}

pub fn fixture(variable: &str) -> Fixture {
    let fixture = std::env::var(variable).unwrap_or_else(|_| {
        panic!("{variable} must name a disposable fixture as user/password@host:port/database")
    });
    let (credentials, address) = fixture.split_once('@').expect("user/password@address");
    let (user, password) = credentials.split_once('/').expect("user/password");
    let (endpoint, database) = address.split_once('/').expect("host:port/database");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    Fixture {
        host: host.into(),
        port: port.parse().expect("fixture port"),
        database: database.into(),
        user: user.into(),
        password: password.into(),
        tls: TlsMode::Prefer,
    }
}

impl Fixture {
    pub fn options(self) -> ConnectionOptions {
        ConnectionOptions::Nosql {
            engine: NosqlEngine::MongoDb,
            proxy: None,
            proxy_secret: None,
            host: self.host,
            port: self.port,
            database: self.database,
            user: self.user,
            password: Some(Secret::new(self.password)),
            ssh_secret: None,
            ssh_jump_secrets: Default::default(),
            ssh_private_key: None,
            ssh_jump_private_keys: Default::default(),
            tls: self.tls,
            root_certificate: None,
            tls_identity: None,
            ssh: None,
        }
    }
}

pub fn options() -> ConnectionOptions {
    fixture("CHOSCORDB_TEST_MONGODB").options()
}

pub async fn connect() -> Box<dyn Connection> {
    MongoDbDriver::default().connect(options()).await.unwrap()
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

pub struct Answer {
    pub columns: Vec<(String, String)>,
    pub rows: Vec<Row>,
    pub summary: QuerySummary,
}

pub async fn run(connection: &mut dyn Connection, text: &str) -> Result<Answer> {
    let mut cursor = connection
        .execute_bounded(text, QueryOptions::default(), BUDGET)
        .await?;
    let rows = drain(&mut *cursor).await?;
    let columns = cursor
        .columns()
        .iter()
        .map(|column| (column.name.clone(), column.database_type.clone()))
        .collect();
    let summary = cursor.summary();
    while cursor.next_result_set().await? {
        drain(&mut *cursor).await?;
    }
    cursor.close().await?;
    Ok(Answer {
        columns,
        rows,
        summary,
    })
}

pub async fn ok(connection: &mut dyn Connection, text: &str) -> Answer {
    run(connection, text)
        .await
        .unwrap_or_else(|error| panic!("{text}: {}", error.message))
}

pub async fn failure(connection: &mut dyn Connection, text: &str) -> DriverError {
    match run(connection, text).await {
        Err(error) => error,
        Ok(_) => panic!("{text}: the statement must fail"),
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
