use choscordb_driver_api::{
    GridEditDriver, ObjectId, Result, SEARCH_EXCERPT_CHARS, SEARCH_EXCERPT_LEAD, SearchClass,
    SearchDialect, SearchScope, SearchTable, SearchWindows, search_scope_filter,
};

pub struct SqliteSearch;

impl SearchDialect for SqliteSearch {
    fn sql(&self) -> GridEditDriver {
        GridEditDriver::Sqlite
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String> {
        let filter = search_scope_filter(self, scope, "t.schema", "t.name", "FALSE")?;
        Ok(format!(
            "SELECT t.schema, t.name, IIF(t.type = 'table', 'table', 'view'), NULL, IIF(t.type = 'table' AND t.wr = 0, 'rowid', ''), c.name, c.type, IIF(c.pk > 0, '1', '0'), '' FROM pragma_table_list t JOIN pragma_table_xinfo(t.name, t.schema) c WHERE {filter} AND t.type IN ('table', 'view', 'virtual') AND t.name NOT LIKE 'sqlite!_%' ESCAPE '!' AND c.hidden <> 1 ORDER BY t.schema, t.name, c.cid"
        ))
    }
    fn object_id(&self, table: &SearchTable) -> ObjectId {
        crate::metadata::graph_id(&table.schema, &table.name)
    }
    fn class(&self, database_type: &str) -> SearchClass {
        if database_type.to_ascii_uppercase().contains("BLOB") {
            SearchClass::Unsearchable
        } else {
            SearchClass::Text
        }
    }
    fn text(&self, column: &str, _class: SearchClass, _database_type: &str) -> String {
        format!("IIF(typeof({column}) = 'blob', NULL, CAST({column} AS TEXT))")
    }
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        if match_case {
            return Ok(format!("INSTR({text}, {}) > 0", self.literal(needle)?));
        }
        Ok(format!("{text} LIKE {} ESCAPE '!'", self.pattern(needle)?))
    }
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String> {
        let needle = self.literal(needle)?;
        Ok(if match_case {
            format!("INSTR({text}, {needle})")
        } else {
            format!("INSTR(LOWER({text}), LOWER({needle}))")
        })
    }
    fn equals(&self, column: &str, needle: &str, database_type: &str) -> Result<String> {
        let literal = self.literal(needle)?;
        if database_type.is_empty() {
            return Ok(format!(
                "({column} = {literal} OR {column} = CAST({literal} AS NUMERIC) AND CAST(CAST({literal} AS NUMERIC) AS TEXT) = {literal})"
            ));
        }
        Ok(format!("{column} = {literal}"))
    }
    fn excerpt(&self, text: &str, position: &str) -> String {
        format!(
            "SUBSTR({text}, MAX(1, {position} - {SEARCH_EXCERPT_LEAD}), {SEARCH_EXCERPT_CHARS})"
        )
    }
    fn windows(&self, table: &SearchTable) -> SearchWindows {
        if table.tag != "rowid" {
            return SearchWindows::Whole;
        }
        ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|name| {
                let mut columns = table.columns.iter();
                !columns.any(|column| column.name.eq_ignore_ascii_case(name))
            })
            .map_or(SearchWindows::Whole, |name| SearchWindows::Key(name.into()))
    }
}
