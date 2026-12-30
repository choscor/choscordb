use crate::object::{ClickHouseObject, Relation};
use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SEARCH_EXCERPT_CHARS, SEARCH_EXCERPT_LEAD, SearchClass,
    SearchDialect, SearchScope, SearchTable, TableRef, clickhouse_value_type, search_scope_filter,
    search_type_name,
};

pub struct ClickHouseSearch;

const SYSTEM: &str = "t.database IN ('system', 'information_schema', 'INFORMATION_SCHEMA')";

impl SearchDialect for ClickHouseSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::ClickHouse
    }
    fn session_sql(&self) -> &'static [&'static str] {
        &["SET max_threads = 2"]
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "t.database", "t.name", SYSTEM)?;
        Ok(format!(
            "SELECT t.database, t.name, if(match(t.engine, 'MergeTree$|^(Log|TinyLog|StripeLog|Memory|EmbeddedRocksDB)$'), 'table', 'view'), toString(t.total_bytes), multiIf(t.engine = 'MaterializedView', 'matview', t.engine = 'Dictionary', 'dictionary', t.engine IN ('View', 'LiveView', 'WindowView'), 'view', 'table'), c.name, c.type, '0', '' FROM system.tables AS t INNER JOIN system.columns AS c ON c.database = t.database AND c.table = t.name WHERE {filter} AND NOT t.is_temporary AND NOT startsWith(t.name, '.inner') ORDER BY t.database, t.name, c.position"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        let relation = match table.tag.as_str() {
            "matview" => Relation::MaterializedView,
            "dictionary" => Relation::Dictionary,
            "view" => Relation::View,
            _ => Relation::Table,
        };
        ClickHouseObject::Relation(TableRef::new(&*table.schema, &*table.name), relation).id()
    }
    fn class(&self, database_type: &str) -> SearchClass {
        let name = search_type_name(clickhouse_value_type(database_type));
        match name.as_str() {
            "string" | "fixedstring" | "enum8" | "enum16" => SearchClass::Text,
            "uuid" => SearchClass::Uuid,
            "bool" | "aggregatefunction" | "nothing" => SearchClass::Unsearchable,
            _ if name.starts_with("int") && !name.starts_with("interval")
                || name.starts_with("uint") =>
            {
                SearchClass::Whole
            }
            _ if name.starts_with("float") || name.starts_with("decimal") || name == "bfloat16" => {
                SearchClass::Number
            }
            _ if name.starts_with("date") || name.starts_with("time") => SearchClass::Time,
            _ => SearchClass::Other,
        }
    }
    fn text(&self, column: &str, _class: SearchClass, _database_type: &str) -> String {
        format!("toString({column})")
    }
    fn equals(&self, column: &str, needle: &str, database_type: &str) -> Result<String> {
        let literal = self.literal(needle)?;
        let name = search_type_name(clickhouse_value_type(database_type));
        Ok(if name.starts_with("enum") {
            format!("toString({column}) = {literal}")
        } else {
            format!("{column} = {literal}")
        })
    }
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        Ok(format!("{} > 0", self.position(text, needle, match_case)?))
    }
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let function = if match_case {
            "positionUTF8"
        } else {
            "positionCaseInsensitiveUTF8"
        };
        Ok(format!("{function}({text}, {})", self.literal(needle)?))
    }
    fn excerpt(&self, text: &str, position: &str) -> String {
        format!(
            "substringUTF8({text}, greatest(1, toInt64({position}) - {SEARCH_EXCERPT_LEAD}), {SEARCH_EXCERPT_CHARS})"
        )
    }
}
