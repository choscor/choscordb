use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, GridEditDriver, NosqlEngine, OracleService,
    Secret, TlsMode,
};
use choscordb_export::SqlDialect;
use std::sync::Arc;

pub struct Server {
    pub dialect: SqlDialect,
    pub editing: GridEditDriver,
    pub connection: Box<dyn Connection>,
}

pub struct Fixture {
    pub driver: Arc<dyn DatabaseDriver>,
    pub options: ConnectionOptions,
}

fn with(driver: impl DatabaseDriver + 'static, options: ConnectionOptions) -> Fixture {
    Fixture {
        driver: Arc::new(driver),
        options,
    }
}

pub async fn open(Fixture { driver, options }: Fixture) -> Server {
    let editing = GridEditDriver::from_id(driver.id()).expect("the driver has an edit dialect");
    Server {
        dialect: editing.into(),
        editing,
        connection: driver
            .connect(options)
            .await
            .unwrap_or_else(|error| panic!("{}", error.message)),
    }
}

fn fixture(variable: &str) -> String {
    std::env::var(variable)
        .unwrap_or_else(|_| panic!("{variable} must name a disposable test server"))
}

pub fn sqlite() -> Fixture {
    let options = ConnectionOptions::Sqlite {
        path: ":memory:".into(),
        read_only: false,
    };
    with(choscordb_driver_sqlite::SqliteDriver, options)
}

pub fn postgres(variable: &str) -> Fixture {
    let fixture = fixture(variable);
    let setting = |name: &str| {
        fixture
            .split_whitespace()
            .filter_map(|part| part.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.trim_matches('\'').to_owned())
    };
    let root = std::env::var_os("CHOSCORDB_TEST_POSTGRES_ROOT_CERTIFICATE")
        .filter(|_| variable == "CHOSCORDB_TEST_POSTGRES");
    let options = ConnectionOptions::Postgres {
        host: setting("host").expect("the fixture names a host"),
        port: setting("port").map_or(5432, |port| port.parse().expect("a port number")),
        database: setting("dbname").unwrap_or_else(|| "postgres".into()),
        user: setting("user").expect("the fixture names a user"),
        password: setting("password").map(Secret::new),
        tls: if root.is_some() {
            TlsMode::VerifyFull
        } else {
            TlsMode::Disable
        },
        root_certificate: root.map(Into::into),
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    };
    with(choscordb_driver_postgres::PostgresDriver, options)
}

fn port(variable: &str, default: u16) -> u16 {
    std::env::var(variable).map_or(default, |port| port.parse().expect("a port number"))
}

fn mysql_options(port: u16, database: &str, secret: Option<&str>) -> ConnectionOptions {
    ConnectionOptions::Mysql {
        host: "127.0.0.1".into(),
        port,
        database: database.into(),
        user: "root".into(),
        password: secret.map(Secret::new),
        tls: TlsMode::Prefer,
        root_certificate: None,
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    }
}

const FIXTURE_SECRET: &str = "choscordb-test-password";

pub fn mysql() -> Fixture {
    let port = port("CHOSCORDB_MYSQL_PORT", 33306);
    let options = mysql_options(port, "choscordb_test", Some(FIXTURE_SECRET));
    with(choscordb_driver_mysql::MysqlDriver, options)
}

pub fn tidb() -> Fixture {
    let options = mysql_options(port("CHOSCORDB_TEST_TIDB_PORT", 4000), "test", None);
    with(choscordb_driver_mysql::MysqlDriver, options)
}

pub fn mariadb() -> Fixture {
    let options = ConnectionOptions::Mariadb {
        host: "127.0.0.1".into(),
        port: port("CHOSCORDB_MARIADB_PORT", 33307),
        database: "choscordb_test".into(),
        user: "root".into(),
        password: Some(Secret::new(FIXTURE_SECRET)),
        tls: TlsMode::Prefer,
        root_certificate: None,
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    };
    with(choscordb_driver_mysql::MariadbDriver, options)
}

struct Address {
    user: String,
    secret: Secret,
    host: String,
    port: u16,
    database: String,
}

fn address(variable: &str) -> Address {
    let fixture = fixture(variable);
    let (credentials, address) = fixture.split_once('@').expect("user/password@address");
    let (user, secret) = credentials.split_once('/').expect("user/password");
    let (endpoint, database) = address.split_once('/').expect("host:port/database");
    let (host, port) = endpoint.rsplit_once(':').expect("host:port");
    Address {
        user: user.into(),
        secret: Secret::new(secret),
        host: host.into(),
        port: port.parse().expect("a port number"),
        database: database.into(),
    }
}

pub fn sqlserver() -> Fixture {
    let address = address("CHOSCORDB_TEST_SQLSERVER");
    let options = ConnectionOptions::SqlServer {
        host: address.host,
        port: address.port,
        database: address.database,
        user: address.user,
        password: Some(address.secret),
        tls: TlsMode::Prefer,
        root_certificate: None,
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    };
    with(choscordb_driver_mssql::SqlServerDriver, options)
}

pub fn oracle(variable: &str) -> Fixture {
    let address = address(variable);
    let options = ConnectionOptions::Oracle {
        host: address.host,
        port: address.port,
        service: OracleService::ServiceName(address.database),
        user: address.user,
        password: Some(address.secret),
        tls: TlsMode::Disable,
        root_certificate: None,
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    };
    with(choscordb_driver_oracle::OracleDriver, options)
}

pub fn duckdb() -> Fixture {
    let library = fixture("CHOSCORDB_TEST_DUCKDB_LIBRARY");
    let options = ConnectionOptions::Duckdb {
        path: ":memory:".into(),
        read_only: false,
    };
    with(
        choscordb_driver_duckdb::DuckDbDriver::new(Some(library.into())),
        options,
    )
}

pub fn clickhouse() -> Fixture {
    let address = address("CHOSCORDB_TEST_CLICKHOUSE");
    let options = ConnectionOptions::ClickHouse {
        host: address.host,
        port: address.port,
        database: address.database,
        user: address.user,
        password: Some(address.secret),
        tls: TlsMode::Disable,
        root_certificate: None,
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    };
    with(choscordb_driver_clickhouse::ClickHouseDriver, options)
}

fn nosql_driver(engine: NosqlEngine) -> Arc<dyn DatabaseDriver> {
    match engine {
        NosqlEngine::MongoDb => Arc::new(choscordb_driver_mongodb::MongoDbDriver::default()),
        NosqlEngine::Redis => Arc::new(choscordb_driver_redis::RedisDriver::default()),
        NosqlEngine::Valkey => Arc::new(choscordb_driver_redis::ValkeyDriver::default()),
        NosqlEngine::Cassandra => Arc::new(choscordb_driver_cassandra::CassandraDriver::default()),
        NosqlEngine::ScyllaDb => Arc::new(choscordb_driver_cassandra::ScyllaDriver::default()),
        NosqlEngine::InfluxDb => Arc::new(choscordb_driver_influx::InfluxDriver::default()),
        NosqlEngine::Elasticsearch => Arc::new(choscordb_driver_elastic::ElasticDriver::default()),
        NosqlEngine::DynamoDb => Arc::new(choscordb_driver_dynamodb::DynamoDriver::default()),
    }
}

pub fn store(engine: NosqlEngine, variable: &str) -> Fixture {
    let address = address(variable);
    let options = ConnectionOptions::Nosql {
        engine,
        host: address.host,
        port: address.port,
        database: address.database,
        user: address.user,
        password: Some(address.secret),
        tls: TlsMode::Prefer,
        root_certificate: None,
        proxy: None,
        proxy_secret: None,
        ssh_secret: None,
        ssh_jump_secrets: Default::default(),
        ssh_private_key: None,
        ssh_jump_private_keys: Default::default(),
        tls_identity: None,
        ssh: None,
    };
    Fixture {
        driver: nosql_driver(engine),
        options,
    }
}

pub async fn nosql(engine: NosqlEngine, variable: &str) -> Box<dyn Connection> {
    let Fixture { driver, options } = store(engine, variable);
    driver
        .connect(options)
        .await
        .unwrap_or_else(|error| panic!("{}", error.message))
}
