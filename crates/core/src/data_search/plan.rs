use super::{DataSearchMatch, DataSearchRequest, SEARCH_ROWS_PER_TABLE, SearchMode};
use choscordb_driver_api::{
    DriverError, ErrorKind, ObjectId, Result, SEARCH_CATALOG_FIELDS, SEARCH_EXCERPT_CHARS,
    SEARCH_EXCERPT_LEAD, SEARCH_WINDOW_PAGES, SEARCH_WINDOW_ROWS, SearchClass, SearchColumn,
    SearchDialect, SearchTable, SearchWindows, Value, search_type_name,
};

pub(super) const ROW_LIMIT: u32 = SEARCH_ROWS_PER_TABLE + 1;
const MAX_NUMBER_CHARS: usize = 60;
const UUID_CHARS: usize = 36;
const FLOATING_TYPES: [&str; 8] = [
    "real",
    "float",
    "double",
    "double precision",
    "binary_float",
    "binary_double",
    "float32",
    "float64",
];

struct SearchedColumn {
    name: String,
    predicate: String,
    excerpt: String,
}

pub(super) struct TablePlan {
    dialect: &'static dyn SearchDialect,
    name: String,
    object: ObjectId,
    source: String,
    target: String,
    columns: Vec<SearchedColumn>,
    keys: Vec<SearchColumn>,
    needle: String,
    pub binary: Vec<String>,
    pub windows: SearchWindows,
}

pub(super) fn text(value: &Value) -> Result<Option<String>> {
    Ok(Some(match value {
        Value::Null => return Ok(None),
        Value::Bool(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => value.to_string(),
        Value::Decimal(text)
        | Value::Text(text)
        | Value::Date(text)
        | Value::Time(text)
        | Value::Timestamp(text)
        | Value::Uuid(text)
        | Value::Json(text)
        | Value::FallbackText { text, .. } => text.clone(),
        Value::Binary(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => {
            return Err(DriverError::new(
                ErrorKind::Internal,
                "The search cannot read a value that the database returned.",
            ));
        }
    }))
}

pub(super) fn add_catalog_row(tables: &mut Vec<SearchTable>, row: &[Value]) -> Result<()> {
    let fields = row.iter().map(text).collect::<Result<Vec<_>>>()?;
    let fields: [Option<String>; SEARCH_CATALOG_FIELDS] = fields.try_into().map_err(|_| {
        DriverError::new(ErrorKind::Internal, "The list of tables has a wrong shape.")
    })?;
    let [
        schema,
        name,
        kind,
        size,
        tag,
        column,
        kind_of_column,
        key,
        _,
    ] = fields;
    let (schema, name) = (schema.unwrap_or_default(), name.unwrap_or_default());
    let column = SearchColumn {
        name: column.unwrap_or_default(),
        database_type: kind_of_column.unwrap_or_default(),
        key: key.as_deref() == Some("1"),
    };
    match tables.last_mut() {
        Some(table) if table.schema == schema && table.name == name => {
            if !table.columns.iter().any(|other| other.name == column.name) {
                table.columns.push(column);
            }
        }
        _ => tables.push(SearchTable {
            schema,
            name,
            view: kind.as_deref() != Some("table"),
            size: size.and_then(|size| size.trim().parse().ok()),
            tag: tag.unwrap_or_default(),
            columns: vec![column],
        }),
    }
    Ok(())
}

pub(super) fn in_search_order(mut tables: Vec<SearchTable>) -> Vec<SearchTable> {
    tables.sort_by_key(|table| (table.view, table.size.unwrap_or_default()));
    tables
}

pub(super) fn display_name(table: &SearchTable) -> String {
    format!("{}.{}", table.schema, table.name)
}

fn is_number(needle: &str) -> bool {
    let digits = needle.strip_prefix('-').unwrap_or(needle);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    needle.len() <= MAX_NUMBER_CHARS && all_digits(whole) && all_digits(fraction)
}

fn can_hold(class: SearchClass, needle: &str, mode: SearchMode) -> bool {
    let only = |allowed: &str| {
        needle
            .chars()
            .all(|c| c.is_ascii_digit() || allowed.contains(c))
    };
    match (class, mode) {
        (SearchClass::Unsearchable, _) => false,
        (SearchClass::Whole | SearchClass::Number, SearchMode::Exact) => is_number(needle),
        (SearchClass::Whole, SearchMode::Contains) => only("-"),
        (SearchClass::Number, SearchMode::Contains) => only("-+.eE"),
        (SearchClass::Uuid, SearchMode::Exact) => {
            needle.len() == UUID_CHARS && only("-abcdefABCDEF")
        }
        (SearchClass::Uuid, SearchMode::Contains) => only("-abcdefABCDEF"),
        (SearchClass::Time, _) => only("-+:./ TZ"),
        (SearchClass::Text | SearchClass::Other, _) => true,
    }
}

fn predicate(
    dialect: &dyn SearchDialect,
    column: (&str, SearchClass, &str),
    request: &DataSearchRequest,
) -> Result<String> {
    let (quoted, class, kind) = column;
    let as_text = dialect.text(quoted, class, kind);
    if request.mode == SearchMode::Contains {
        return dialect.contains(&as_text, &request.text, request.match_case);
    }
    let floating = FLOATING_TYPES.contains(&search_type_name(kind).as_str());
    match class {
        SearchClass::Text | SearchClass::Uuid => dialect.equals(quoted, &request.text, kind),
        SearchClass::Whole | SearchClass::Number if !floating => {
            Ok(format!("{quoted} = {}", request.text))
        }
        _ => Ok(format!("{as_text} = {}", dialect.literal(&request.text)?)),
    }
}

fn excerpt(
    dialect: &dyn SearchDialect,
    as_text: &str,
    request: &DataSearchRequest,
) -> Result<String> {
    let position = match request.mode {
        SearchMode::Contains => dialect.position(as_text, &request.text, request.match_case)?,
        SearchMode::Exact => "1".into(),
    };
    Ok(dialect.excerpt(as_text, &position))
}

impl TablePlan {
    pub(super) fn new(
        dialect: &'static dyn SearchDialect,
        table: SearchTable,
        request: &DataSearchRequest,
    ) -> Result<Self> {
        let mut columns = Vec::new();
        let mut binary = Vec::new();
        for column in &table.columns {
            let class = dialect.class(&column.database_type);
            if class == SearchClass::Unsearchable {
                binary.push(column.name.clone());
            }
            if !can_hold(class, &request.text, request.mode) {
                continue;
            }
            let quoted = dialect.quote(&column.name)?;
            let as_text = dialect.text(&quoted, class, &column.database_type);
            columns.push(SearchedColumn {
                name: column.name.clone(),
                predicate: predicate(dialect, (&quoted, class, &column.database_type), request)?,
                excerpt: excerpt(dialect, &as_text, request)?,
            });
        }
        Ok(Self {
            dialect,
            name: display_name(&table),
            object: dialect.object_id(&table),
            source: dialect.source(&table)?,
            target: dialect.qualified(&table)?,
            columns,
            windows: dialect.windows(&table),
            keys: table.columns.into_iter().filter(|c| c.key).collect(),
            needle: match request.mode {
                SearchMode::Contains => request.text.to_lowercase(),
                SearchMode::Exact => String::new(),
            },
            binary,
        })
    }
    pub(super) fn has_columns(&self) -> bool {
        !self.columns.is_empty()
    }
    fn key_text(&self, key: &SearchColumn) -> Result<String> {
        let quoted = self.dialect.quote(&key.name)?;
        let class = self.dialect.class(&key.database_type);
        Ok(self.dialect.text(&quoted, class, &key.database_type))
    }
    pub(super) fn select(&self, window: Option<&str>, limit: u32) -> Result<String> {
        let mut list = Vec::with_capacity(self.columns.len() + self.keys.len());
        for (index, column) in self.columns.iter().enumerate() {
            list.push(format!(
                "CASE WHEN {} THEN {} END AS choscor_m{index}",
                column.predicate, column.excerpt
            ));
        }
        for (index, key) in self.keys.iter().enumerate() {
            list.push(format!("{} AS choscor_k{index}", self.key_text(key)?));
        }
        let any: Vec<_> = self.columns.iter().map(|c| c.predicate.as_str()).collect();
        let any = any.join(" OR ");
        let filter = match window {
            Some(window) => format!("{window} AND ({any})"),
            None => any,
        };
        let rest = format!("FROM {} WHERE {filter}", self.source);
        Ok(self.dialect.limited(&list.join(", "), &rest, limit))
    }
    pub(super) fn page_window(&self, start: u64, pages: u64) -> (String, Option<u64>) {
        let end = start + SEARCH_WINDOW_PAGES;
        if end >= pages {
            return (format!("ctid >= '({start},0)'::tid"), None);
        }
        let window = format!("ctid >= '({start},0)'::tid AND ctid < '({end},0)'::tid");
        (window, Some(end))
    }
    pub(super) fn key_bound(&self, key: &str, after: Option<&str>) -> Result<String> {
        let key = self.dialect.quote(key)?;
        let filter = after.map_or(String::new(), |after| format!(" WHERE {key} > {after}"));
        let rest = format!("FROM {}{filter} ORDER BY {key}", self.source);
        let keys =
            self.dialect
                .limited(&format!("{key} AS choscor_key"), &rest, SEARCH_WINDOW_ROWS);
        Ok(format!(
            "SELECT MAX(choscor_key) AS choscor_bound FROM ({keys}) choscor_window"
        ))
    }
    pub(super) fn key_window(&self, key: &str, after: Option<&str>, upto: &str) -> Result<String> {
        let key = self.dialect.quote(key)?;
        Ok(match after {
            Some(after) => format!("{key} > {after} AND {key} <= {upto}"),
            None => format!("{key} <= {upto}"),
        })
    }
    pub(super) fn matches(&self, row: &[Value]) -> Result<Vec<DataSearchMatch>> {
        let (cells, keys) = row.split_at_checked(self.columns.len()).ok_or_else(|| {
            DriverError::new(ErrorKind::Internal, "A search result has a wrong shape.")
        })?;
        let keys = keys.iter().map(text).collect::<Result<Vec<_>>>()?;
        let mut matches = Vec::new();
        for (column, cell) in self.columns.iter().zip(cells) {
            if let Some(value) = text(cell)? {
                matches.push(DataSearchMatch {
                    table: self.name.clone(),
                    object: self.object.clone(),
                    column: column.name.clone(),
                    value: self.shown(&value),
                    row: self.row_label(&keys),
                    sql: self.open_sql(&keys, column)?,
                });
            }
        }
        Ok(matches)
    }
    fn shown(&self, excerpt: &str) -> String {
        let lead = SEARCH_EXCERPT_LEAD as usize;
        let cut_before = !self.needle.is_empty()
            && excerpt
                .to_lowercase()
                .find(&self.needle)
                .and_then(|at| excerpt.get(..at))
                .is_some_and(|before| before.chars().count() == lead);
        let cut_after = excerpt.chars().count() >= SEARCH_EXCERPT_CHARS as usize;
        let mut shown = String::with_capacity(excerpt.len() + 6);
        if cut_before {
            shown.push('…');
        }
        shown.extend(
            excerpt
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c }),
        );
        if cut_after {
            shown.push('…');
        }
        shown
    }
    fn row_label(&self, values: &[Option<String>]) -> String {
        let pairs: Vec<_> = self
            .keys
            .iter()
            .zip(values)
            .filter_map(|(key, value)| Some(format!("{} = {}", key.name, value.as_ref()?)))
            .collect();
        pairs.join(", ")
    }
    fn open_sql(&self, values: &[Option<String>], column: &SearchedColumn) -> Result<String> {
        let mut filters = Vec::with_capacity(self.keys.len());
        for (key, value) in self.keys.iter().zip(values) {
            if let Some(value) = value {
                filters.push(self.key_filter(key, value)?);
            }
        }
        if filters.is_empty() {
            filters.push(column.predicate.clone());
        }
        Ok(format!(
            "SELECT *\nFROM {}\nWHERE {}",
            self.target,
            filters.join("\n  AND ")
        ))
    }
    fn key_filter(&self, key: &SearchColumn, value: &str) -> Result<String> {
        let quoted = self.dialect.quote(&key.name)?;
        let literal = self.dialect.literal(value)?;
        let class = self.dialect.class(&key.database_type);
        Ok(match class {
            SearchClass::Whole | SearchClass::Number if is_number(value) => {
                format!("{quoted} = {value}")
            }
            SearchClass::Text | SearchClass::Uuid => format!("{quoted} = {literal}"),
            _ => format!("{} = {literal}", self.key_text(key)?),
        })
    }
}
