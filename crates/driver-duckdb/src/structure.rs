use choscordb_driver_api::{GridEditDriver, StructureChangeKind, StructureDialect};

pub(crate) struct DuckDbStructure;

impl StructureDialect for DuckDbStructure {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Duckdb
    }
    fn column_types(&self) -> &'static [&'static str] {
        &[
            "INTEGER",
            "BIGINT",
            "SMALLINT",
            "HUGEINT",
            "BOOLEAN",
            "DOUBLE",
            "FLOAT",
            "DECIMAL(18,3)",
            "VARCHAR",
            "DATE",
            "TIME",
            "TIMESTAMP",
            "TIMESTAMP WITH TIME ZONE",
            "INTERVAL",
            "UUID",
            "JSON",
            "BLOB",
        ]
    }
    fn rebuild_reason(&self, kind: StructureChangeKind) -> Option<&'static str> {
        matches!(
            kind,
            StructureChangeKind::AddForeignKey | StructureChangeKind::DropKey
        )
        .then_some("DuckDB needs a new table for this change.")
    }
    fn column_alter_reason(&self) -> Option<&'static str> {
        None
    }
    fn column_comment_reason(&self) -> Option<&'static str> {
        None
    }
}
