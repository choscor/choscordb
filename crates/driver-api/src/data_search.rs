use crate::{
    DriverError, ErrorKind, GridEditDriver, ObjectId, Result, clickhouse, grid_edit::quoted,
};

pub const SEARCH_CATALOG_FIELDS: usize = 9;
pub const SEARCH_EXCERPT_CHARS: u32 = 200;
pub const SEARCH_EXCERPT_LEAD: u32 = 40;
pub const SEARCH_WINDOW_PAGES: u64 = 16_384;
pub const SEARCH_WINDOW_ROWS: u32 = 50_000;
pub const SEARCH_WINDOW_BYTES: u64 = 64 * 1024 * 1024;
const LIKE_ESCAPE: char = '!';

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchClass {
    #[default]
    Text,
    Whole,
    Number,
    Uuid,
    Time,
    Other,
    Unsearchable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchScope {
    pub schema: Option<String>,
    pub table: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchColumn {
    pub name: String,
    pub database_type: String,
    pub key: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchTable {
    pub schema: String,
    pub name: String,
    pub view: bool,
    pub size: Option<u64>,
    pub tag: String,
    pub columns: Vec<SearchColumn>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SearchWindows {
    #[default]
    Whole,
    Pages(u64),
    Key(String),
}

pub trait SearchDialect: Send + Sync {
    fn sql(&self) -> GridEditDriver;
    fn session_sql(&self) -> &'static [&'static str] {
        &[]
    }
    fn tables_sql(&self, scope: &SearchScope) -> Result<String>;
    fn object_id(&self, table: &SearchTable) -> ObjectId;
    fn class(&self, database_type: &str) -> SearchClass;
    fn text(&self, column: &str, class: SearchClass, database_type: &str) -> String;
    fn contains(&self, text: &str, needle: &str, match_case: bool) -> Result<String>;
    fn position(&self, text: &str, needle: &str, match_case: bool) -> Result<String>;
    fn windows(&self, _table: &SearchTable) -> SearchWindows {
        SearchWindows::Whole
    }
    fn equals(&self, column: &str, needle: &str, _database_type: &str) -> Result<String> {
        Ok(format!("{column} = {}", self.literal(needle)?))
    }
    fn excerpt(&self, text: &str, position: &str) -> String {
        format!(
            "SUBSTR({text}, GREATEST(1, {position} - {SEARCH_EXCERPT_LEAD}), {SEARCH_EXCERPT_CHARS})"
        )
    }
    fn source(&self, table: &SearchTable) -> Result<String> {
        self.qualified(table)
    }
    fn limited(&self, list: &str, rest: &str, limit: u32) -> String {
        format!("SELECT {list} {rest} LIMIT {limit}")
    }
    fn quote(&self, name: &str) -> Result<String> {
        quoted(name, self.sql()).map_err(|error| invalid(error.message()))
    }
    fn qualified(&self, table: &SearchTable) -> Result<String> {
        Ok(format!(
            "{}.{}",
            self.quote(&table.schema)?,
            self.quote(&table.name)?
        ))
    }
    fn literal(&self, text: &str) -> Result<String> {
        sql_text_literal(self.sql(), text)
    }
    fn pattern(&self, needle: &str) -> Result<String> {
        let mut escaped = String::with_capacity(needle.len() + 2);
        escaped.push('%');
        for character in needle.chars() {
            let bracket = character == '[' && self.sql() == GridEditDriver::SqlServer;
            if bracket || matches!(character, '%' | '_' | LIKE_ESCAPE) {
                escaped.push(LIKE_ESCAPE);
            }
            escaped.push(character);
        }
        escaped.push('%');
        self.literal(&escaped)
    }
}

fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

pub fn sql_text_literal(driver: GridEditDriver, text: &str) -> Result<String> {
    if driver == GridEditDriver::ClickHouse {
        return Ok(clickhouse::literal(text).replace('\0', "\\0"));
    }
    if driver == GridEditDriver::Mysql && text.contains(['\\', '\0']) {
        return Ok(format!(
            "CONVERT(X'{}' USING utf8mb4)",
            crate::lowercase_hex(text.as_bytes())
        ));
    }
    if text.contains('\0') {
        return Err(invalid("SQL text literal contains NUL"));
    }
    let doubled = text.replace('\'', "''");
    Ok(match driver {
        GridEditDriver::SqlServer => format!("N'{doubled}'"),
        GridEditDriver::Postgres if text.contains('\\') => {
            format!("E'{}'", doubled.replace('\\', "\\\\"))
        }
        _ => format!("'{doubled}'"),
    })
}

pub fn search_scope_filter(
    dialect: &dyn SearchDialect,
    scope: &SearchScope,
    schema: &str,
    table: &str,
    system: &str,
) -> Result<String> {
    let mut filter = match &scope.schema {
        Some(name) => format!("{schema} = {}", dialect.literal(name)?),
        None => format!("NOT ({system})"),
    };
    if let Some(name) = &scope.table {
        filter.push_str(&format!(" AND {table} = {}", dialect.literal(name)?));
    }
    Ok(filter)
}

pub fn search_type_name(database_type: &str) -> String {
    database_type
        .split('(')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

pub fn key_window(table: &SearchTable, whole: impl Fn(&str) -> bool) -> SearchWindows {
    let mut keys = table.columns.iter().filter(|column| column.key);
    match (keys.next(), keys.next()) {
        (Some(key), None)
            if !table.view
                && table.size.is_none_or(|size| size > SEARCH_WINDOW_BYTES)
                && whole(&key.database_type) =>
        {
            SearchWindows::Key(key.name.clone())
        }
        _ => SearchWindows::Whole,
    }
}
