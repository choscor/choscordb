use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataModel {
    Relational,
    Document,
    KeyValue,
    WideColumn,
    TimeSeries,
    Search,
}

impl DataModel {
    pub const ALL: [Self; 6] = [
        Self::Relational,
        Self::Document,
        Self::KeyValue,
        Self::WideColumn,
        Self::TimeSeries,
        Self::Search,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Relational => "SQL",
            Self::Document => "Document",
            Self::KeyValue => "Key-value",
            Self::WideColumn => "Wide-column",
            Self::TimeSeries => "Time-series",
            Self::Search => "Search",
        }
    }

    pub fn dataset(self) -> &'static str {
        match self {
            Self::Relational | Self::WideColumn => "table",
            Self::Document => "collection",
            Self::KeyValue => "key group",
            Self::TimeSeries => "measurement",
            Self::Search => "index",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NosqlEngine {
    MongoDb,
    Redis,
    Valkey,
    Cassandra,
    ScyllaDb,
    InfluxDb,
    Elasticsearch,
    DynamoDb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NosqlTraits {
    pub id: &'static str,
    pub label: &'static str,
    pub models: &'static [DataModel],
    pub port: u16,
    pub user_optional: bool,
    pub database_help: &'static str,
    pub tls_note: &'static str,
    pub backup_help: &'static str,
}

fn wide_column(id: &'static str, label: &'static str) -> NosqlTraits {
    NosqlTraits {
        id,
        label,
        models: &[DataModel::WideColumn],
        port: 9042,
        user_optional: true,
        database_help: "Enter the name of a keyspace. If empty, write the keyspace in each statement, for example shop.orders.",
        tls_note: "",
        backup_help: "ChoscorDB cannot back up or restore this database. Use nodetool snapshot.",
    }
}

fn key_value(id: &'static str, label: &'static str) -> NosqlTraits {
    NosqlTraits {
        id,
        label,
        models: &[DataModel::KeyValue],
        port: 6379,
        user_optional: true,
        database_help: "Enter the number of the database. If empty, the connection opens database 0.",
        tls_note: "",
        backup_help: "ChoscorDB cannot back up or restore this database. Use redis-cli --rdb or a copy of the RDB file.",
    }
}

impl NosqlTraits {
    pub fn dataset(&self) -> &'static str {
        self.models.first().map_or("table", |model| model.dataset())
    }
}

impl NosqlEngine {
    pub const ALL: [Self; 8] = [
        Self::MongoDb,
        Self::Redis,
        Self::Valkey,
        Self::Cassandra,
        Self::ScyllaDb,
        Self::InfluxDb,
        Self::Elasticsearch,
        Self::DynamoDb,
    ];

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|engine| engine.traits().id == id)
    }

    pub fn traits(self) -> NosqlTraits {
        match self {
            Self::MongoDb => NosqlTraits {
                id: "mongodb",
                label: "MongoDB",
                models: &[DataModel::Document],
                port: 27017,
                user_optional: true,
                database_help: "If empty, the connection opens the test database. The username must exist in the admin database or in this database.",
                tls_note: "",
                backup_help: "ChoscorDB cannot back up or restore MongoDB databases. Use mongodump and mongorestore.",
            },
            Self::Redis => key_value("redis", "Redis"),
            Self::Valkey => key_value("valkey", "Valkey"),
            Self::Cassandra => wide_column("cassandra", "Cassandra"),
            Self::ScyllaDb => wide_column("scylladb", "ScyllaDB"),
            Self::DynamoDb => NosqlTraits {
                id: "dynamodb",
                label: "Amazon DynamoDB",
                models: &[DataModel::KeyValue, DataModel::Document],
                port: 443,
                user_optional: false,
                database_help: "Enter the AWS region, for example us-east-1. If it is empty, ChoscorDB uses the region in the host name. The username is the access key ID and the password is the secret access key. For a temporary key, add a colon and its token to the password.",
                tls_note: "",
                backup_help: "ChoscorDB cannot back up or restore this database. Use the backups of DynamoDB.",
            },
            Self::Elasticsearch => NosqlTraits {
                id: "elasticsearch",
                label: "Elasticsearch",
                models: &[DataModel::Search, DataModel::Document],
                port: 9200,
                user_optional: true,
                database_help: "Enter an index name or a pattern, for example logs-*, to show only these indices. To sign in with an API key, leave the username empty and enter the key as the password.",
                tls_note: "",
                backup_help: "ChoscorDB cannot back up or restore this database. Use a snapshot of the server.",
            },
            Self::InfluxDb => NosqlTraits {
                id: "influxdb",
                label: "InfluxDB",
                models: &[DataModel::TimeSeries],
                port: 8086,
                user_optional: true,
                database_help: "Enter the name of a database or a bucket. To sign in with a token, leave the username empty and enter the token as the password.",
                tls_note: "",
                backup_help: "ChoscorDB cannot back up or restore this database. Use influxd backup or influx backup.",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverEntry {
    pub id: &'static str,
    pub label: &'static str,
    pub model: DataModel,
    pub initial: bool,
}

const INITIAL_DRIVER: &str = "sqlite";

const RELATIONAL: [(&str, &str); 8] = [
    ("postgres", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("mariadb", "MariaDB"),
    ("oracle", "Oracle"),
    ("sqlserver", "SQL Server"),
    ("clickhouse", "ClickHouse"),
    ("sqlite", "SQLite"),
    ("duckdb", "DuckDB"),
];

pub fn driver_catalog() -> Vec<DriverEntry> {
    let relational = RELATIONAL.into_iter().map(|(id, label)| DriverEntry {
        id,
        label,
        model: DataModel::Relational,
        initial: id == INITIAL_DRIVER,
    });
    let nosql = DataModel::ALL.into_iter().flat_map(|model| {
        NosqlEngine::ALL
            .into_iter()
            .map(NosqlEngine::traits)
            .filter(move |traits| traits.models.first() == Some(&model))
            .map(move |traits| DriverEntry {
                id: traits.id,
                label: traits.label,
                model,
                initial: false,
            })
    });
    relational.chain(nosql).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_engine_is_in_the_catalog_one_time_and_resolves_from_its_id() {
        let catalog = driver_catalog();
        for engine in NosqlEngine::ALL {
            let id = engine.traits().id;
            assert_eq!(NosqlEngine::from_id(id), Some(engine));
            assert_eq!(catalog.iter().filter(|entry| entry.id == id).count(), 1);
            assert_eq!(serde_json::to_value(engine).unwrap(), id);
        }
        assert_eq!(NosqlEngine::from_id("postgres"), None);
        assert_eq!(catalog.iter().filter(|entry| entry.initial).count(), 1);
        assert_eq!(catalog.len(), RELATIONAL.len() + NosqlEngine::ALL.len());
    }

    #[test]
    fn the_catalog_keeps_the_databases_of_one_model_together() {
        let mut models: Vec<_> = driver_catalog().iter().map(|entry| entry.model).collect();
        models.dedup();
        assert_eq!(models, DataModel::ALL);
    }
}
