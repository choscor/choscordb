use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SEARCH_WINDOW_PAGES, SearchClass, SearchDialect, SearchScope,
    SearchTable, SearchWindows, search_scope_filter, search_type_name,
};

pub struct PostgresSearch;

const SYSTEM: &str =
    "n.nspname IN ('information_schema', 'crdb_internal') OR n.nspname LIKE 'pg!_%' ESCAPE '!'";

impl SearchDialect for PostgresSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Postgres
    }
    fn session_sql(&self) -> &'static [&'static str] {
        &[
            "SELECT set_config(name, '0', false) FROM pg_catalog.pg_settings WHERE name = 'max_parallel_workers_per_gather'",
        ]
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "n.nspname", "c.relname", SYSTEM)?;
        Ok(format!(
            "SELECT n.nspname::text, c.relname::text, CASE WHEN c.relkind = 'r' THEN 'table' ELSE 'view' END, CASE WHEN c.relkind = 'r' AND c.relpages > 0 THEN (c.relpages::bigint)::text END, c.oid::text || CASE WHEN c.relkind = 'r' AND current_setting('server_version_num')::int >= 140000 THEN ':pages' ELSE '' END, a.attname::text, pg_catalog.format_type(a.atttypid, a.atttypmod)::text, CASE WHEN a.attnum = ANY(k.conkey) THEN '1' ELSE '0' END, '' FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace JOIN pg_catalog.pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped LEFT JOIN pg_catalog.pg_constraint k ON k.conrelid = c.oid AND k.contype = 'p' WHERE {filter} AND c.relkind IN ('r', 'v', 'm', 'f') ORDER BY c.oid, a.attnum"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        let oid = table.tag.split(':').next().unwrap_or_default();
        ObjectId(format!("pg:relation:{oid}"))
    }
    fn class(&self, database_type: &str) -> SearchClass {
        if database_type.ends_with("[]") {
            return SearchClass::Other;
        }
        let name = search_type_name(database_type);
        match name.as_str() {
            "text" | "character varying" | "character" | "name" | "citext" => SearchClass::Text,
            "smallint" | "integer" | "bigint" => SearchClass::Whole,
            "numeric" | "real" | "double precision" => SearchClass::Number,
            "uuid" => SearchClass::Uuid,
            "date" => SearchClass::Time,
            "bytea" | "boolean" | "\"char\"" => SearchClass::Unsearchable,
            _ if name.starts_with("timestamp") || name.starts_with("time") => SearchClass::Time,
            _ => SearchClass::Other,
        }
    }
    fn text(&self, column: &str, class: SearchClass, _database_type: &str) -> String {
        if class == SearchClass::Text {
            column.into()
        } else {
            format!("{column}::text")
        }
    }
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let operator = if match_case { "LIKE" } else { "ILIKE" };
        Ok(format!(
            "{text} {operator} {} ESCAPE '!'",
            self.pattern(needle)?
        ))
    }
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let needle = self.literal(needle)?;
        Ok(if match_case {
            format!("strpos({text}::text, {needle})")
        } else {
            format!("strpos(lower({text}::text), lower({needle}))")
        })
    }
    fn excerpt(&self, text: &str, position: &str) -> String {
        format!(
            "substr({text}::text, greatest(1, {position} - {}), {})",
            choscordb_driver_api::SEARCH_EXCERPT_LEAD,
            choscordb_driver_api::SEARCH_EXCERPT_CHARS
        )
    }
    fn source(&self, table: &SearchTable) -> Result<String> {
        let name = self.qualified(table)?;
        Ok(if table.view {
            name
        } else {
            format!("ONLY {name}")
        })
    }
    fn windows(&self, table: &SearchTable) -> SearchWindows {
        match table.size {
            Some(pages) if pages > SEARCH_WINDOW_PAGES && table.tag.ends_with(":pages") => {
                SearchWindows::Pages(pages)
            }
            _ => SearchWindows::Whole,
        }
    }
}
