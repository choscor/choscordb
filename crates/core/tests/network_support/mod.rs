#![allow(
    dead_code,
    reason = "each test binary uses a part of the network helpers"
)]
pub mod proxy;

use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, NosqlEngine, OracleService, PageSize,
    QueryOptions, Result, Row, Secret, SshTunnel, TlsIdentity, TlsMode,
};
use std::path::PathBuf;

pub const BUDGET: usize = 64 * 1024;

pub fn driver(id: &str) -> Box<dyn DatabaseDriver> {
    match id {
        "postgres" => Box::new(choscordb_driver_postgres::PostgresDriver),
        "mysql" => Box::new(choscordb_driver_mysql::MysqlDriver),
        "mariadb" => Box::new(choscordb_driver_mysql::MariadbDriver),
        "sqlserver" => Box::new(choscordb_driver_mssql::SqlServerDriver),
        "oracle" => Box::new(choscordb_driver_oracle::OracleDriver),
        "clickhouse" => Box::new(choscordb_driver_clickhouse::ClickHouseDriver),
        "mongodb" => Box::new(choscordb_driver_mongodb::MongoDbDriver::default()),
        "redis" => Box::new(choscordb_driver_redis::RedisDriver::default()),
        "valkey" => Box::new(choscordb_driver_redis::ValkeyDriver::default()),
        "elasticsearch" => Box::new(choscordb_driver_elastic::ElasticDriver::default()),
        "dynamodb" => Box::new(choscordb_driver_dynamodb::DynamoDriver::default()),
        "influxdb" => Box::new(choscordb_driver_influx::InfluxDriver::default()),
        "cassandra" => Box::new(choscordb_driver_cassandra::CassandraDriver::default()),
        "scylladb" => Box::new(choscordb_driver_cassandra::ScyllaDriver::default()),
        other => panic!("add the driver {other} to the network tests"),
    }
}

pub fn ping(driver: &str) -> &'static str {
    match driver {
        "mongodb" => "db.runCommand({ ping: 1 })",
        "redis" | "valkey" => "PING",
        "cassandra" | "scylladb" => "SELECT cluster_name FROM system.local",
        "influxdb" => "SHOW RETENTION POLICIES ON fixture",
        "elasticsearch" => "GET /_cluster/health",
        _ => "SELECT 1",
    }
}

pub fn manifest() -> serde_json::Value {
    let servers = std::env::var("CHOSCORDB_NETWORK_MATRIX")
        .expect("start the servers with scripts/integration/network_matrix.py");
    serde_json::from_str(&servers).unwrap()
}

pub fn live_targets(manifest: &serde_json::Value) -> Vec<(String, Target)> {
    manifest["products"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, product)| {
            let text = |key: &str| product[key].as_str().unwrap().to_owned();
            let port = u16::try_from(product["ports"]["ssl"].as_u64().unwrap()).unwrap();
            let mut target = Target::unreachable(&text("driver"), "127.0.0.1", port);
            target.database = text("database");
            target.user = text("user");
            target.password = text("password");
            target.mode = TlsMode::Require;
            (name.clone(), target)
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct ClientFiles {
    pub certificate: PathBuf,
    pub key: PathBuf,
    pub password: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub driver: String,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    pub mode: TlsMode,
    pub ca: Option<PathBuf>,
    pub client: Option<ClientFiles>,
    pub ssh: Option<SshTunnel>,
}

impl Target {
    pub fn unreachable(driver: &str, host: &str, port: u16) -> Self {
        Self {
            driver: driver.into(),
            host: host.into(),
            port,
            database: match driver {
                "redis" | "valkey" => "0".into(),
                "cassandra" | "scylladb" | "elasticsearch" => String::new(),
                _ => "fixture".into(),
            },
            user: "fixture_user".into(),
            password: "fixture_password".into(),
            mode: TlsMode::Prefer,
            ca: None,
            client: None,
            ssh: None,
        }
    }

    pub fn options(&self) -> ConnectionOptions {
        macro_rules! server {
            ($variant:ident { $($field:ident: $value:expr),* }) => {
                ConnectionOptions::$variant {
                    $($field: $value,)*
                    proxy: None,
                    proxy_secret: None,
                    host: self.host.clone(),
                    port: self.port,
                    user: self.user.clone(),
                    password: Some(Secret::new(self.password.clone())),
                    ssh_secret: None,
                    ssh_jump_secrets: Default::default(),
                    ssh_private_key: None,
                    ssh_jump_private_keys: Default::default(),
                    tls: self.mode.clone(),
                    root_certificate: self.ca.clone(),
                    tls_identity: self.client.as_ref().map(|client| TlsIdentity {
                        path: client.certificate.clone(),
                        key_path: Some(client.key.clone()),
                        password: client.password.clone().map(Secret::new),
                    }),
                    ssh: self.ssh.clone(),
                }
            };
        }
        let database = self.database.clone();
        match self.driver.as_str() {
            "postgres" => server!(Postgres { database: database }),
            "mysql" => server!(Mysql { database: database }),
            "mariadb" => server!(Mariadb { database: database }),
            "sqlserver" => server!(SqlServer { database: database }),
            "clickhouse" => server!(ClickHouse { database: database }),
            "oracle" => server!(Oracle {
                service: OracleService::ServiceName(database)
            }),
            other => server!(Nosql {
                engine: NosqlEngine::from_id(other).expect("a driver of the network tests"),
                database: database
            }),
        }
    }

    pub async fn connect(&self) -> Result<Box<dyn Connection>> {
        driver(&self.driver).connect(self.options()).await
    }
}

pub async fn rows(connection: &mut dyn Connection, sql: &str) -> Result<Vec<Row>> {
    rows_with(connection, sql, QueryOptions::default()).await
}

pub async fn rows_with(
    connection: &mut dyn Connection,
    sql: &str,
    options: QueryOptions,
) -> Result<Vec<Row>> {
    let mut cursor = connection.execute_bounded(sql, options, BUDGET).await?;
    let mut rows = Vec::new();
    loop {
        let page = cursor
            .fetch_page_bounded(PageSize::default(), BUDGET)
            .await?;
        rows.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    cursor.close().await?;
    Ok(rows)
}
