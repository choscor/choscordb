use crate::object::{Name, OracleObject, Relation};
use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SearchClass, SearchDialect, SearchScope, SearchTable,
    search_scope_filter, search_type_name,
};

pub struct OracleSearch;

const SYSTEM: &str =
    "c.owner IN (SELECT u.username FROM all_users u WHERE u.oracle_maintained = 'Y')";

impl SearchDialect for OracleSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Oracle
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "c.owner", "c.table_name", SYSTEM)?;
        Ok(format!(
            "SELECT c.owner, c.table_name, CASE WHEN t.table_name IS NOT NULL AND m.mview_name IS NULL AND t.external = 'NO' THEN 'table' ELSE 'view' END, TO_CHAR(t.blocks), CASE WHEN m.mview_name IS NOT NULL THEN 'mview' WHEN t.table_name IS NULL THEN 'view' ELSE 'table' END, c.column_name, c.data_type, CASE WHEN EXISTS (SELECT 1 FROM all_constraints k JOIN all_cons_columns kc ON kc.owner = k.owner AND kc.constraint_name = k.constraint_name AND kc.table_name = k.table_name WHERE k.owner = c.owner AND k.table_name = c.table_name AND k.constraint_type = 'P' AND kc.column_name = c.column_name) THEN '1' ELSE '0' END, '' FROM all_tab_cols c LEFT JOIN (SELECT a.owner, a.table_name, a.blocks, CASE WHEN x.table_name IS NULL THEN 'NO' ELSE 'YES' END AS external FROM all_tables a LEFT JOIN all_external_tables x ON x.owner = a.owner AND x.table_name = a.table_name WHERE a.nested = 'NO' AND a.secondary = 'N') t ON t.owner = c.owner AND t.table_name = c.table_name LEFT JOIN all_mviews m ON m.owner = c.owner AND m.mview_name = c.table_name LEFT JOIN all_views v ON v.owner = c.owner AND v.view_name = c.table_name WHERE {filter} AND c.hidden_column = 'NO' AND (t.table_name IS NOT NULL OR v.view_name IS NOT NULL) ORDER BY c.owner, c.table_name, c.column_id"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        let relation = match table.tag.as_str() {
            "mview" => Relation::MaterializedView,
            "view" => Relation::View,
            _ => Relation::Table,
        };
        OracleObject::Relation(Name::new(&*table.schema, &*table.name), relation).id()
    }
    fn class(&self, database_type: &str) -> SearchClass {
        let name = search_type_name(database_type);
        match name.as_str() {
            "varchar2" | "nvarchar2" | "char" | "nchar" | "clob" | "nclob" => SearchClass::Text,
            "number" | "float" | "binary_float" | "binary_double" => SearchClass::Number,
            "date" => SearchClass::Time,
            _ if name.starts_with("timestamp") => SearchClass::Time,
            _ => SearchClass::Unsearchable,
        }
    }
    fn text(&self, column: &str, class: SearchClass, database_type: &str) -> String {
        match class {
            SearchClass::Number => {
                format!("TO_CHAR({column}, 'TM9', 'NLS_NUMERIC_CHARACTERS=''.,''')")
            }
            SearchClass::Time if search_type_name(database_type) == "date" => {
                format!("TO_CHAR({column}, 'YYYY-MM-DD HH24:MI:SS')")
            }
            SearchClass::Time => format!("TO_CHAR({column}, 'YYYY-MM-DD HH24:MI:SS.FF')"),
            _ => column.into(),
        }
    }
    fn equals(&self, column: &str, needle: &str, database_type: &str) -> Result<String> {
        let literal = self.literal(needle)?;
        Ok(match search_type_name(database_type).as_str() {
            "clob" => format!("DBMS_LOB.COMPARE({column}, TO_CLOB({literal})) = 0"),
            "nclob" => format!("DBMS_LOB.COMPARE({column}, TO_NCLOB({literal})) = 0"),
            _ => format!("{column} = {literal}"),
        })
    }
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let pattern = self.pattern(needle)?;
        Ok(if match_case {
            format!("{text} LIKE {pattern} ESCAPE '!'")
        } else {
            format!("UPPER({text}) LIKE UPPER({pattern}) ESCAPE '!'")
        })
    }
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let needle = self.literal(needle)?;
        Ok(if match_case {
            format!("INSTR({text}, {needle})")
        } else {
            format!("INSTR(UPPER({text}), UPPER({needle}))")
        })
    }
    fn excerpt(&self, text: &str, position: &str) -> String {
        format!(
            "TO_CHAR(SUBSTR({text}, GREATEST(1, {position} - {}), {}))",
            choscordb_driver_api::SEARCH_EXCERPT_LEAD,
            choscordb_driver_api::SEARCH_EXCERPT_CHARS
        )
    }
    fn limited(&self, list: &str, rest: &str, limit: u32) -> String {
        format!("SELECT {list} {rest} FETCH FIRST {limit} ROWS ONLY")
    }
}
