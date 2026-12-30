use crate::object::{DuckDbObject, Entity};
use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SearchClass, SearchDialect, SearchScope, SearchTable,
    TableRef, search_scope_filter, search_type_name,
};

pub struct DuckDbSearch;

impl SearchDialect for DuckDbSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Duckdb
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "c.schema_name", "c.table_name", "FALSE")?;
        Ok(format!(
            "SELECT c.schema_name, c.table_name, if(t.table_name IS NULL, 'view', 'table'), t.estimated_size::VARCHAR, '', c.column_name, c.data_type, if(list_contains(k.constraint_column_names, c.column_name), '1', '0'), '' FROM duckdb_columns() c LEFT JOIN duckdb_tables() t ON t.database_name = c.database_name AND t.schema_name = c.schema_name AND t.table_name = c.table_name LEFT JOIN duckdb_constraints() k ON k.database_name = c.database_name AND k.schema_name = c.schema_name AND k.table_name = c.table_name AND k.constraint_type = 'PRIMARY KEY' WHERE c.database_name = current_database() AND NOT c.internal AND {filter} ORDER BY c.schema_name, c.table_name, c.column_index"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        let entity = if table.view {
            Entity::View
        } else {
            Entity::Table
        };
        DuckDbObject::Entity(entity, TableRef::new(&*table.schema, &*table.name)).id()
    }
    fn class(&self, database_type: &str) -> SearchClass {
        if database_type.ends_with(']') {
            return SearchClass::Other;
        }
        let name = search_type_name(database_type);
        match name.as_str() {
            "varchar" => SearchClass::Text,
            "tinyint" | "smallint" | "integer" | "bigint" | "hugeint" | "utinyint"
            | "usmallint" | "uinteger" | "ubigint" | "uhugeint" => SearchClass::Whole,
            "decimal" | "float" | "double" => SearchClass::Number,
            "uuid" => SearchClass::Uuid,
            "date" => SearchClass::Time,
            "blob" | "bit" | "boolean" | "geometry" => SearchClass::Unsearchable,
            _ if name.starts_with("time") => SearchClass::Time,
            _ => SearchClass::Other,
        }
    }
    fn text(&self, column: &str, class: SearchClass, _database_type: &str) -> String {
        if class == SearchClass::Text {
            column.into()
        } else {
            format!("CAST({column} AS VARCHAR)")
        }
    }
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        if match_case {
            return Ok(format!("contains({text}, {})", self.literal(needle)?));
        }
        Ok(format!("{text} ILIKE {} ESCAPE '!'", self.pattern(needle)?))
    }
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let needle = self.literal(needle)?;
        Ok(if match_case {
            format!("strpos({text}, {needle})")
        } else {
            format!("strpos(lower({text}), lower({needle}))")
        })
    }
}
