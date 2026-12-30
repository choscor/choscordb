use crate::object::{Relation, SqlServerObject};
use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SEARCH_EXCERPT_CHARS, SEARCH_EXCERPT_LEAD, SearchClass,
    SearchDialect, SearchScope, SearchTable, SearchWindows, TableRef, key_window,
    search_scope_filter, search_type_name,
};

pub struct SqlServerSearch;

impl SearchDialect for SqlServerSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::SqlServer
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "s.name", "o.name", "o.is_ms_shipped = 1")?;
        Ok(format!(
            "SELECT s.name, o.name, CASE WHEN o.type = 'U' AND NOT EXISTS (SELECT 1 FROM sys.external_tables e WHERE e.object_id = o.object_id) THEN 'table' ELSE 'view' END, CONVERT(varchar(30), (SELECT SUM(p.rows) * 1024 FROM sys.partitions p WHERE p.object_id = o.object_id AND p.index_id IN (0, 1))), CASE WHEN EXISTS (SELECT 1 FROM sys.indexes i WHERE i.object_id = o.object_id AND i.is_primary_key = 1 AND i.type = 1) THEN 'clustered' ELSE '' END, c.name, TYPE_NAME(c.system_type_id) + CASE WHEN c.system_type_id = 240 THEN ' clr' ELSE '' END, CASE WHEN EXISTS (SELECT 1 FROM sys.indexes i JOIN sys.index_columns k ON k.object_id = i.object_id AND k.index_id = i.index_id WHERE i.object_id = o.object_id AND i.is_primary_key = 1 AND k.column_id = c.column_id) THEN '1' ELSE '0' END, '' FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id JOIN sys.columns c ON c.object_id = o.object_id WHERE {filter} AND o.type IN ('U', 'V') ORDER BY s.name, o.name, c.column_id"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        let relation = if table.view {
            Relation::View
        } else {
            Relation::Table
        };
        SqlServerObject::Relation(TableRef::new(&*table.schema, &*table.name), relation).id()
    }
    fn class(&self, database_type: &str) -> SearchClass {
        match search_type_name(database_type).as_str() {
            "char" | "varchar" | "nchar" | "nvarchar" | "sysname" => SearchClass::Text,
            "tinyint" | "smallint" | "int" | "bigint" => SearchClass::Whole,
            "decimal" | "numeric" | "real" | "float" | "money" | "smallmoney" => {
                SearchClass::Number
            }
            "uniqueidentifier" => SearchClass::Uuid,
            "date" | "time" | "datetime" | "smalldatetime" | "datetime2" | "datetimeoffset" => {
                SearchClass::Time
            }
            "text" | "ntext" | "xml" | "json" | "sql_variant" => SearchClass::Other,
            _ => SearchClass::Unsearchable,
        }
    }
    fn text(&self, column: &str, class: SearchClass, database_type: &str) -> String {
        match class {
            SearchClass::Text => column.into(),
            SearchClass::Time => format!("CONVERT(nvarchar(40), {column}, 121)"),
            SearchClass::Other if search_type_name(database_type) == "sql_variant" => {
                format!("CONVERT(nvarchar(4000), {column})")
            }
            SearchClass::Other => format!("CONVERT(nvarchar(max), {column})"),
            _ => format!("CONVERT(nvarchar(60), {column})"),
        }
    }
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        Ok(format!(
            "{text} COLLATE {} LIKE {} ESCAPE '!'",
            collation(match_case),
            self.pattern(needle)?
        ))
    }
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        Ok(format!(
            "CHARINDEX({}, {text} COLLATE {})",
            self.literal(needle)?,
            collation(match_case)
        ))
    }
    fn excerpt(&self, text: &str, position: &str) -> String {
        format!(
            "SUBSTRING({text}, CASE WHEN {position} > {SEARCH_EXCERPT_LEAD} THEN {position} - {SEARCH_EXCERPT_LEAD} ELSE 1 END, {SEARCH_EXCERPT_CHARS})"
        )
    }
    fn limited(&self, list: &str, rest: &str, limit: u32) -> String {
        format!("SELECT TOP ({limit}) {list} {rest}")
    }
    fn windows(&self, table: &SearchTable) -> SearchWindows {
        if table.tag != "clustered" {
            return SearchWindows::Whole;
        }
        key_window(table, |database_type| {
            self.class(database_type) == SearchClass::Whole
        })
    }
}

fn collation(match_case: bool) -> &'static str {
    if match_case {
        "Latin1_General_100_BIN2"
    } else {
        "Latin1_General_100_CI_AS"
    }
}
