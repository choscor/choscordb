use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataModel {
    Relational,
    Document,
}

impl DataModel {
    pub const ALL: [Self; 2] = [Self::Relational, Self::Document];

    pub fn label(self) -> &'static str {
        match self {
            Self::Relational => "SQL",
            Self::Document => "Document",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NosqlEngine {
    MongoDb,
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

impl NosqlEngine {
    pub const ALL: [Self; 1] = [Self::MongoDb];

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
