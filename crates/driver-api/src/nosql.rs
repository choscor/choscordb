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
pub struct Dataset {
    pub one: &'static str,
    pub many: &'static str,
    pub label: &'static str,
}

impl Dataset {
    const TABLE: Self = Self {
        one: "table",
        many: "tables",
        label: "Tables",
    };
    const COLLECTION: Self = Self {
        one: "collection",
        many: "collections",
        label: "Collections",
    };
    const KEY_GROUP: Self = Self {
        one: "key group",
        many: "key groups",
        label: "Key groups",
    };
    const MEASUREMENT: Self = Self {
        one: "measurement",
        many: "measurements",
        label: "Measurements",
    };
    const INDEX: Self = Self {
        one: "index",
        many: "indices",
        label: "Indices",
    };

    pub fn of(driver: &str) -> Self {
        NosqlEngine::from_id(driver).map_or(Self::TABLE, |engine| engine.traits().dataset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignInLabels {
    pub database: &'static str,
    pub user: &'static str,
    pub password: &'static str,
}

impl SignInLabels {
    pub const USUAL: Self = Self {
        database: "Database",
        user: "Username",
        password: "Password",
    };
}

impl Default for SignInLabels {
    fn default() -> Self {
        Self::USUAL
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NosqlTraits {
    pub id: &'static str,
    pub label: &'static str,
    pub models: &'static [DataModel],
    pub host: Option<&'static str>,
    pub dataset: Dataset,
    pub port: u16,
    pub user_optional: bool,
    pub sign_in: SignInLabels,
    pub database_help: &'static str,
    pub tls_note: &'static str,
    pub backup_holds: &'static str,
    pub backup_moment: &'static str,
}

fn wide_column(id: &'static str, label: &'static str) -> NosqlTraits {
    NosqlTraits {
        id,
        label,
        models: &[DataModel::WideColumn],
        host: None,
        dataset: Dataset::TABLE,
        port: 9042,
        user_optional: true,
        sign_in: SignInLabels {
            database: "Keyspace",
            ..SignInLabels::USUAL
        },
        database_help: "Enter the name of a keyspace. If empty, write the keyspace in each statement, for example shop.orders.",
        tls_note: "",
        backup_holds: "The file holds the tables, types, indexes, materialized views and rows of this keyspace. A value that expires keeps the time that it has left. The file does not hold users, permissions, functions, the settings of the keyspace or the write time of each value.",
        backup_moment: "The rows are read one after another. A change during the backup can be in one row and not in another.",
    }
}

fn mongodb() -> NosqlTraits {
    NosqlTraits {
        id: "mongodb",
        label: "MongoDB",
        models: &[DataModel::Document],
        host: None,
        dataset: Dataset::COLLECTION,
        port: 27017,
        user_optional: true,
        sign_in: SignInLabels::USUAL,
        database_help: "If empty, the connection opens the test database. The username must exist in the admin database or in this database.",
        tls_note: "",
        backup_holds: "The file holds the collections, views, indexes, validation rules and documents of this database. It does not hold users, roles or sharding settings.",
        backup_moment: "MongoDB reads the collections one after another. A change during the backup can be in one collection and not in another.",
    }
}

fn dynamodb() -> NosqlTraits {
    NosqlTraits {
        id: "dynamodb",
        label: "Amazon DynamoDB",
        models: &[DataModel::KeyValue, DataModel::Document],
        host: Some("dynamodb.us-east-1.amazonaws.com"),
        dataset: Dataset::TABLE,
        port: 443,
        user_optional: false,
        sign_in: SignInLabels {
            database: "Region",
            user: "Access key ID",
            password: "Secret access key",
        },
        database_help: "Enter the AWS region, for example us-east-1. If it is empty, ChoscorDB uses the region in the host name. For a temporary key, add a colon and its token to the secret access key.",
        tls_note: "",
        backup_holds: "The file holds the tables, indexes and items of this region. It does not hold permissions, tags, alarms, automatic scaling, encryption keys or replicas.",
        backup_moment: "DynamoDB reads the items one after another. A change during the backup can be in one item and not in another.",
    }
}

fn elasticsearch() -> NosqlTraits {
    NosqlTraits {
        id: "elasticsearch",
        label: "Elasticsearch",
        models: &[DataModel::Search, DataModel::Document],
        host: None,
        dataset: Dataset::INDEX,
        port: 9200,
        user_optional: true,
        sign_in: SignInLabels {
            database: "Index pattern",
            password: "Password or API key",
            ..SignInLabels::USUAL
        },
        database_help: "Enter an index name or a pattern, for example logs-*, to show only these indices. To sign in with an API key, leave the username empty and enter the key as the password.",
        tls_note: "",
        backup_holds: "The file holds the indices that this connection shows, with their settings, mappings, aliases and documents. It does not hold users, roles, templates or pipelines.",
        backup_moment: "Elasticsearch reads each index at one moment, one index after another. A change during the backup can be in one index and not in another.",
    }
}

fn influxdb() -> NosqlTraits {
    NosqlTraits {
        id: "influxdb",
        label: "InfluxDB",
        models: &[DataModel::TimeSeries],
        host: None,
        dataset: Dataset::MEASUREMENT,
        port: 8086,
        user_optional: true,
        sign_in: SignInLabels {
            database: "Database or bucket",
            password: "Password or token",
            ..SignInLabels::USUAL
        },
        database_help: "Enter the name of a database or a bucket. To sign in with a token, leave the username empty and enter the token as the password.",
        tls_note: "",
        backup_holds: "The file holds the measurements and points of this database. It does not hold users, tokens, tasks or the settings of the database.",
        backup_moment: "InfluxDB reads the measurements one after another. A change during the backup can be in one measurement and not in another.",
    }
}

fn key_value(id: &'static str, label: &'static str) -> NosqlTraits {
    NosqlTraits {
        id,
        label,
        models: &[DataModel::KeyValue],
        host: None,
        dataset: Dataset::KEY_GROUP,
        port: 6379,
        user_optional: true,
        sign_in: SignInLabels::USUAL,
        database_help: "Enter the number of the database. If empty, the connection opens database 0.",
        tls_note: "",
        backup_holds: "The file holds the keys of this database. A key that expires keeps the time that it has left. The file does not hold users, functions, settings or the other databases of the server.",
        backup_moment: "The keys are read one after another. A change during the backup can be in one key and not in another.",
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

    pub fn format(self) -> Self {
        match self {
            Self::Valkey => Self::Redis,
            Self::ScyllaDb => Self::Cassandra,
            engine => engine,
        }
    }

    pub fn traits(self) -> NosqlTraits {
        match self {
            Self::MongoDb => mongodb(),
            Self::Redis => key_value("redis", "Redis"),
            Self::Valkey => key_value("valkey", "Valkey"),
            Self::Cassandra => wide_column("cassandra", "Cassandra"),
            Self::ScyllaDb => wide_column("scylladb", "ScyllaDB"),
            Self::DynamoDb => dynamodb(),
            Self::Elasticsearch => elasticsearch(),
            Self::InfluxDb => influxdb(),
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
