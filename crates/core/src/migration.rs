pub(crate) mod column_kind;
pub(crate) mod literal;
pub(crate) mod plan;
mod stored_value;
mod target_type;

use crate::table_export::TableExportObject;
use choscordb_driver_api::Row;
use plan::SourceTable;

pub const MAX_MIGRATION_TABLES: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRequest {
    pub tables: Vec<TableExportObject>,
}

impl MigrationRequest {
    pub fn copyable(object: &TableExportObject) -> bool {
        object.kind == "table"
    }

    pub fn error(&self) -> Option<String> {
        if self.tables.is_empty() {
            return Some("Choose one or more tables to copy.".into());
        }
        if self.tables.len() > MAX_MIGRATION_TABLES {
            return Some(format!(
                "Copy up to {MAX_MIGRATION_TABLES} tables at a time."
            ));
        }
        let only_tables = self.tables.iter().all(Self::copyable);
        (!only_tables).then(|| "Only tables can be copied to another connection.".into())
    }
}

pub(crate) enum SourceMessage {
    Tables(Vec<SourceTable>),
    Rows(Vec<Row>),
    TableEnd(u64),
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

    pub fn text(self) -> &'static str {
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
}
