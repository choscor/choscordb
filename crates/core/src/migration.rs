pub(crate) mod column_kind;
pub(crate) mod literal;
pub(crate) mod plan;
mod stored_value;
mod target_type;

use crate::backup::ScriptProduct;
use crate::backup_archive::ArchiveHead;
use crate::table_export::TableExportObject;
use choscordb_driver_api::{GridEditDriver, NosqlEngine, Row};
use plan::{Product, SourceTable};

pub const MAX_MIGRATION_TABLES: usize = 500;

#[derive(Clone, Copy, Debug)]
pub(crate) enum MigrationPair {
    Sql(Product, Product),
    Store(ScriptProduct, ScriptProduct),
}

const SQL_NAMES: &str = "a SQL database";

fn copy_target(engine: NosqlEngine) -> String {
    let partners: Vec<_> = NosqlEngine::ALL
        .into_iter()
        .filter(|other| other.format() == engine.format())
        .map(|other| other.traits().label)
        .collect();
    partners.join(" or ")
}

fn sql_product(id: &str) -> Option<Product> {
    let family = crate::BackupFamily::from_driver(id)?;
    Some(Product {
        id: family.id(),
        driver: GridEditDriver::from_id(id)?,
    })
}

fn store_product(engine: NosqlEngine) -> ScriptProduct {
    ScriptProduct {
        id: engine.traits().id,
        sql: None,
    }
}

impl MigrationPair {
    pub(crate) fn between(source: &str, target: &str) -> Result<Self, String> {
        let engines = (NosqlEngine::from_id(source), NosqlEngine::from_id(target));
        let (engine, wanted) = match engines {
            (Some(source), Some(target)) if source.format() == target.format() => {
                return Ok(Self::Store(store_product(source), store_product(target)));
            }
            (None, None) => {
                return sql_product(source)
                    .zip(sql_product(target))
                    .map(|(source, target)| Self::Sql(source, target))
                    .ok_or_else(|| "This driver cannot copy data.".to_owned());
            }
            (Some(engine), _) => (engine.traits().label, copy_target(engine)),
            (None, Some(engine)) => (engine.traits().label, SQL_NAMES.to_owned()),
        };
        Err(match engines.0 {
            Some(_) => format!(
                "{engine} data can only go to {wanted}. Another database stores its values in a different form, so a copy would change or lose some of them."
            ),
            None => format!(
                "Rows of a SQL database cannot go to {engine}. It stores its values in a different form, so a copy would change or lose some of them. Choose {wanted}."
            ),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRequest {
    pub tables: Vec<TableExportObject>,
}

impl MigrationRequest {
    pub fn copyable(object: &TableExportObject) -> bool {
        object.kind == "table"
    }

    pub fn blocked(source: &str, target: &str) -> Option<String> {
        MigrationPair::between(source, target).err()
    }

    pub fn error(&self) -> Option<String> {
        if self.tables.is_empty() {
            return Some("Choose what to copy.".into());
        }
        if self.tables.len() > MAX_MIGRATION_TABLES {
            return Some(format!("Copy up to {MAX_MIGRATION_TABLES} at a time."));
        }
        let only_tables = self.tables.iter().all(Self::copyable);
        (!only_tables).then(|| "Only tables can be copied to another connection.".into())
    }
}

pub(crate) enum SourceMessage {
    Tables(Vec<SourceTable>),
    Rows(Vec<Row>),
    TableEnd(u64),
    Head(ArchiveHead),
    Steps(String, u64),
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigrationLimit {
    Copied,
    NotCopied,
    Refused,
}

impl MigrationLimit {
    pub const ALL: [Self; 3] = [Self::Copied, Self::NotCopied, Self::Refused];

    pub fn text(self, source: &str) -> &'static str {
        if let Some(engine) = NosqlEngine::from_id(source) {
            return self.store_text(engine);
        }
        match self {
            Self::Copied => {
                "ChoscorDB creates each table in the default schema of the target and copies its columns, rows, primary key and foreign keys."
            }
            Self::NotCopied => {
                "It does not copy defaults, automatic numbers, indexes, checks, triggers or views."
            }
            Self::Refused => {
                "It does not change a table that exists. If one value cannot be stored without a change, the copy stops and removes the new tables."
            }
        }
    }

    fn store_text(self, engine: NosqlEngine) -> &'static str {
        match (self, engine.format()) {
            (Self::Copied, NosqlEngine::Redis) => {
                "ChoscorDB copies the keys into the database of the target connection. The group * has every key. A key that expires keeps the time that it has left."
            }
            (Self::Copied, NosqlEngine::Cassandra) => {
                "ChoscorDB creates each table in the keyspace of the target connection and copies its columns, indexes and rows. A value that expires keeps the time that it has left."
            }
            (Self::Copied, NosqlEngine::InfluxDb) => {
                "ChoscorDB copies the points of each measurement into the database of the target connection."
            }
            (Self::Copied, NosqlEngine::MongoDb) => {
                "ChoscorDB creates each collection in the database of the target connection and copies its documents, indexes and validation rules."
            }
            (Self::Copied, NosqlEngine::Elasticsearch) => {
                "ChoscorDB creates each index on the target server and copies its settings, mappings, aliases and documents."
            }
            (Self::Copied, _) => {
                "ChoscorDB creates each table in the region of the target connection and copies its indexes and items."
            }
            (Self::NotCopied, NosqlEngine::Cassandra) => {
                "It copies the types that a table uses. It does not copy materialized views or write times. If the target already has a type, the fields must be the same."
            }
            (Self::NotCopied, NosqlEngine::Elasticsearch) => {
                "It does not copy data streams, templates, pipelines or permissions."
            }
            (Self::NotCopied, NosqlEngine::Redis) => {
                "It does not copy users or permissions. Streams, modules and hashes with fields that expire can need a target of the same product and version."
            }
            (Self::NotCopied, _) => "It does not copy users or permissions.",
            (Self::Refused, NosqlEngine::Redis) => {
                "It does not change a key that exists. If one key cannot be copied, the copy stops and removes the new keys."
            }
            (Self::Refused, _) => {
                "It does not change data that exists. If one part cannot be copied, the copy stops and removes the new data."
            }
        }
    }
}
