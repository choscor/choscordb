use choscordb_driver_api::{GridEditDriver, StructureChangeKind, StructureDialect};

pub(crate) struct SqlServerStructure;

impl StructureDialect for SqlServerStructure {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::SqlServer
    }
    fn column_types(&self) -> &'static [&'static str] {
        &[
            "INT",
            "BIGINT",
            "SMALLINT",
            "TINYINT",
            "BIT",
            "DECIMAL(10,2)",
            "MONEY",
            "FLOAT",
            "REAL",
            "NVARCHAR(255)",
            "NVARCHAR(max)",
            "VARCHAR(255)",
            "VARCHAR(max)",
            "DATE",
            "TIME",
            "DATETIME2",
            "DATETIMEOFFSET",
            "UNIQUEIDENTIFIER",
            "XML",
            "VARBINARY(max)",
        ]
    }
    fn rebuild_reason(&self, _: StructureChangeKind) -> Option<&'static str> {
        None
    }
    fn column_alter_reason(&self) -> Option<&'static str> {
        None
    }
    fn column_comment_reason(&self) -> Option<&'static str> {
        Some("ChoscorDB cannot write a SQL Server column comment.")
    }
}
