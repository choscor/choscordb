use choscordb_driver_api::{GridEditDriver, StructureChangeKind, StructureDialect};

pub(crate) struct ClickHouseStructure;

impl StructureDialect for ClickHouseStructure {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::ClickHouse
    }
    fn column_types(&self) -> &'static [&'static str] {
        &[
            "String",
            "Int32",
            "Int64",
            "UInt32",
            "UInt64",
            "Float64",
            "Decimal(18, 3)",
            "Bool",
            "Date",
            "Date32",
            "DateTime",
            "DateTime64(3)",
            "UUID",
            "LowCardinality(String)",
            "Array(String)",
            "Map(String, String)",
            "IPv4",
            "IPv6",
            "JSON",
        ]
    }
    fn create_reason(&self, kind: StructureChangeKind) -> Option<&'static str> {
        (kind == StructureChangeKind::AddForeignKey).then_some("ClickHouse has no foreign keys.")
    }
    fn rebuild_reason(&self, kind: StructureChangeKind) -> Option<&'static str> {
        match kind {
            StructureChangeKind::PrimaryKey => {
                Some("ClickHouse sets the primary key when it creates the table.")
            }
            StructureChangeKind::AddForeignKey => Some("ClickHouse has no foreign keys."),
            StructureChangeKind::DropKey => {
                Some("ClickHouse cannot drop the primary key of a table.")
            }
            _ => None,
        }
    }
    fn column_alter_reason(&self) -> Option<&'static str> {
        None
    }
    fn column_comment_reason(&self) -> Option<&'static str> {
        None
    }
}
