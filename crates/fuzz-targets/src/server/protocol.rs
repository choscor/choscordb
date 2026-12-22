use choscordb_driver_api::{ConnectionOptions, DatabaseDriver, Secret, TlsMode};
use choscordb_driver_mssql::SqlServerDriver;
use choscordb_driver_mysql::MysqlDriver;
use choscordb_driver_postgres::PostgresDriver;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Postgres,
    Mysql,
    Tds,
}

pub struct Server {
    pub target: &'static str,
    pub protocol: Protocol,
}

pub const SERVERS: &[Server] = &[
    Server {
        target: "postgres_server",
        protocol: Protocol::Postgres,
    },
    Server {
        target: "mysql_server",
        protocol: Protocol::Mysql,
    },
    Server {
        target: "sql_server",
        protocol: Protocol::Tds,
    },
];

pub struct Account {
    pub database: String,
    pub user: String,
    pub password: Option<String>,
}

impl Protocol {
    pub(crate) fn driver(self) -> &'static dyn DatabaseDriver {
        match self {
            Self::Postgres => &PostgresDriver,
            Self::Mysql => &MysqlDriver,
            Self::Tds => &SqlServerDriver,
        }
    }

    pub(crate) fn options(self, port: u16, account: &Account) -> ConnectionOptions {
        let host = "127.0.0.1".into();
        let database = account.database.clone();
        let user = account.user.clone();
        let password = account.password.as_deref().map(Secret::new);
        macro_rules! options {
            ($server:ident) => {
                ConnectionOptions::$server {
                    proxy: None,
                    proxy_secret: None,
                    host,
                    port,
                    database,
                    user,
                    password,
                    ssh_secret: None,
                    ssh_jump_secrets: Default::default(),
                    ssh_private_key: None,
                    ssh_jump_private_keys: Default::default(),
                    tls: TlsMode::Disable,
                    root_certificate: None,
                    tls_identity: None,
                    ssh: None,
                }
            };
        }
        match self {
            Self::Postgres => options!(Postgres),
            Self::Mysql => options!(Mysql),
            Self::Tds => options!(SqlServer),
        }
    }
}
