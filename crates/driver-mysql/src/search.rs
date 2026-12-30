use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SearchClass, SearchDialect, SearchScope, SearchTable,
    SearchWindows, key_window, search_scope_filter, search_type_name,
};

pub struct MysqlSearch;

const SYSTEM: &str =
    "LOWER(t.TABLE_SCHEMA) IN ('information_schema', 'mysql', 'performance_schema', 'sys')";

impl SearchDialect for MysqlSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Mysql
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "t.TABLE_SCHEMA", "t.TABLE_NAME", SYSTEM)?;
        Ok(format!(
            "SELECT t.TABLE_SCHEMA, t.TABLE_NAME, CASE WHEN t.TABLE_TYPE IN ('BASE TABLE', 'SYSTEM VERSIONED') AND COALESCE(t.ENGINE, '') NOT IN ('FEDERATED', 'CONNECT', 'SPIDER', 'MRG_MYISAM') THEN 'table' ELSE 'view' END, CAST(t.DATA_LENGTH AS CHAR), COALESCE(t.ENGINE, ''), c.COLUMN_NAME, CAST(c.COLUMN_TYPE AS CHAR), CASE WHEN c.COLUMN_KEY = 'PRI' THEN '1' ELSE '0' END, '' FROM information_schema.TABLES t JOIN information_schema.COLUMNS c ON c.TABLE_SCHEMA = t.TABLE_SCHEMA AND c.TABLE_NAME = t.TABLE_NAME WHERE {filter} AND t.TABLE_TYPE IN ('BASE TABLE', 'SYSTEM VERSIONED', 'VIEW') ORDER BY t.TABLE_SCHEMA, t.TABLE_NAME, c.ORDINAL_POSITION"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        crate::id(&[&table.schema, &table.name])
    }
    fn class(&self, database_type: &str) -> SearchClass {
        let name = search_type_name(database_type);
        match name.split(' ').next().unwrap_or_default() {
            "char" | "varchar" | "tinytext" | "text" | "mediumtext" | "longtext" | "enum"
            | "set" => SearchClass::Text,
            "tinyint" | "smallint" | "mediumint" | "int" | "bigint" | "year" => SearchClass::Whole,
            "decimal" | "float" | "double" => SearchClass::Number,
            "date" | "datetime" | "timestamp" | "time" => SearchClass::Time,
            "json" | "uuid" | "inet4" | "inet6" => SearchClass::Other,
            _ => SearchClass::Unsearchable,
        }
    }
    fn text(&self, column: &str, _class: SearchClass, _database_type: &str) -> String {
        format!("CONVERT({column} USING utf8mb4)")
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
            "LOCATE({}, {text} COLLATE {})",
            self.literal(needle)?,
            collation(match_case)
        ))
    }
    fn windows(&self, table: &SearchTable) -> SearchWindows {
        if table.tag != "InnoDB" {
            return SearchWindows::Whole;
        }
        key_window(table, |database_type| {
            self.class(database_type) == SearchClass::Whole
        })
    }
}

fn collation(match_case: bool) -> &'static str {
    if match_case {
        "utf8mb4_bin"
    } else {
        "utf8mb4_unicode_ci"
    }
}
