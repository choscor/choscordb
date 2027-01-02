use crate::{EditStatement, GridCellExpression, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEditDriver {
    Sqlite,
    Postgres,
    Mysql,
    Oracle,
    SqlServer,
    Duckdb,
    ClickHouse,
}

impl GridEditDriver {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "sqlite" => Some(Self::Sqlite),
            "postgres" => Some(Self::Postgres),
            "mysql" | "mariadb" => Some(Self::Mysql),
            "oracle" => Some(Self::Oracle),
            "sqlserver" => Some(Self::SqlServer),
            "duckdb" => Some(Self::Duckdb),
            "clickhouse" => Some(Self::ClickHouse),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GridEditColumn {
    pub name: String,
    pub result_name: String,
    pub database_type: String,
    pub key: bool,
    pub generated: bool,
    pub enum_source_column: String,
    pub enum_choices: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct GridEditRow {
    pub current: Vec<Value>,
    pub original: Vec<Value>,
    pub touched: Vec<bool>,
    pub expressions: Vec<Option<GridCellExpression>>,
    pub inserted: bool,
    pub deleted: bool,
}

#[derive(Clone, Debug)]
pub struct GridEditRequest<D = GridEditDriver> {
    pub driver: D,
    pub qualified_name: String,
    pub parameter_style: String,
    pub reason: String,
    pub object_read_only: bool,
    pub columns: Vec<GridEditColumn>,
    pub rows: Vec<GridEditRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GridEditability {
    pub editable: Vec<bool>,
    pub insert_editable: Vec<bool>,
    pub key_columns: Vec<bool>,
    pub can_insert: bool,
    pub can_delete: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PlannedGridEdit {
    pub statement: EditStatement,
    pub parameter_types: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GridEditPlan {
    pub statements: Vec<PlannedGridEdit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEditError {
    InvalidShape,
    UnsupportedTarget,
    InvalidIdentifier,
    ColumnNotEditable,
    UnsafeOriginal,
    OpaqueMatch,
    DeferredParameter,
    OpaqueParameter,
    DefaultUnsupported,
    BinaryReviewLimit,
    NoStatements,
    DriverUnsupported,
    IntegerRange,
    InvalidValue,
    MissingKey,
    NotReversible,
    AddedValueUnknown,
}

pub(crate) const INTEGER_RANGE: &str =
    "A number is outside the range of its column type. Enter a smaller number.";

pub(crate) fn integer_fits(driver: GridEditDriver, database_type: &str, value: &Value) -> bool {
    if driver != GridEditDriver::ClickHouse {
        return true;
    }
    match value {
        Value::Integer(number) => {
            crate::clickhouse::integer_fits(database_type, &number.to_string())
        }
        Value::Text(text) => crate::clickhouse::integer_fits(database_type, text),
        _ => true,
    }
}

impl GridEditError {
    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidShape => "The grid edit rows do not match the result columns.",
            Self::UnsupportedTarget => "The selected result is not editable.",
            Self::InvalidIdentifier => "The edit target contains an invalid identifier.",
            Self::ColumnNotEditable => "The selected column cannot be edited.",
            Self::UnsafeOriginal => "Cannot safely compare a deferred or binary original value.",
            Self::OpaqueMatch => {
                "Cannot safely delete or match a row using a fallback or unavailable value."
            }
            Self::DeferredParameter => "Deferred values cannot be bound to grid edits.",
            Self::OpaqueParameter => "Fallback or unavailable values cannot be edited.",
            Self::DefaultUnsupported => "SQLite cannot set an existing row to the column default.",
            Self::BinaryReviewLimit => {
                "Binary parameter exceeds the 64 KiB review limit; narrow the edit."
            }
            Self::NoStatements => "There are no applicable grid changes.",
            Self::DriverUnsupported => "This connection does not support result edits.",
            Self::NotReversible | Self::AddedValueUnknown => self.undo_message(),
            Self::IntegerRange | Self::InvalidValue | Self::MissingKey => self.value_message(),
        }
    }
    fn undo_message(self) -> &'static str {
        match self {
            Self::AddedValueUnknown => {
                "The database filled in values of the new row. To remove the row, delete it and apply."
            }
            _ => "The database cannot restore these rows exactly.",
        }
    }
    fn value_message(self) -> &'static str {
        match self {
            Self::IntegerRange => INTEGER_RANGE,
            Self::MissingKey => "Enter a value in the key column of each new row.",
            _ => "A value does not match the type of its field.",
        }
    }
}

impl std::fmt::Display for GridEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for GridEditError {}

fn opaque(value: &Value) -> bool {
    matches!(
        value,
        Value::FallbackText { .. } | Value::Unavailable { .. }
    )
}

fn unresolved(value: &Value) -> bool {
    matches!(
        value,
        Value::Deferred { .. } | Value::DeferredFallback { .. } | Value::Binary(_)
    )
}

fn comparable_postgres_type(database_type: &str) -> bool {
    let database_type = database_type.to_ascii_lowercase();
    matches!(
        database_type.as_str(),
        "integer"
            | "int2"
            | "int4"
            | "int8"
            | "bigint"
            | "smallint"
            | "bool"
            | "boolean"
            | "text"
            | "uuid"
            | "date"
            | "inet"
            | "cidr"
            | "time"
            | "timetz"
            | "time without time zone"
            | "time with time zone"
            | "bpchar"
            | "float4"
            | "float8"
            | "real"
            | "double precision"
            | "jsonb"
    ) || ["timestamp", "character", "varchar", "numeric", "decimal"]
        .iter()
        .any(|prefix| database_type.starts_with(prefix))
}

pub fn grid_edit_shaped<D>(request: &GridEditRequest<D>) -> bool {
    let width = request.columns.len();
    width > 0
        && request.rows.iter().all(|row| {
            row.current.len() == width
                && row.touched.len() == width
                && (row.expressions.is_empty() || row.expressions.len() == width)
                && (row.inserted || row.original.len() == width)
        })
}

fn parameter_style(driver: GridEditDriver) -> Option<&'static str> {
    match driver {
        GridEditDriver::Postgres | GridEditDriver::Duckdb => Some("$"),
        GridEditDriver::Sqlite | GridEditDriver::Mysql | GridEditDriver::ClickHouse => Some("?"),
        GridEditDriver::SqlServer => Some("@P"),
        GridEditDriver::Oracle => None,
    }
}

pub fn grid_not_editable<D>(request: &GridEditRequest<D>) -> GridEditability {
    let width = request.columns.len();
    GridEditability {
        editable: vec![false; width],
        insert_editable: vec![false; width],
        key_columns: request.columns.iter().map(|column| column.key).collect(),
        ..Default::default()
    }
}

pub fn grid_editability(request: &GridEditRequest) -> GridEditability {
    let mut result = grid_not_editable(request);
    if let Err(error) = null_safe_equal(request.driver) {
        result.reason = Some(error.to_string());
        return result;
    }
    let valid_style = parameter_style(request.driver) == Some(request.parameter_style.as_str());
    if !valid_qualified(&request.qualified_name, request.driver) || !valid_style {
        return result;
    }
    let keyed = request.driver != GridEditDriver::ClickHouse;
    grid_row_editability(request, keyed, unresolved)
}

fn refusal<D>(request: &GridEditRequest<D>) -> Option<String> {
    let inserts_only = request.object_read_only && inserts_allowed(&request.reason);
    if !request.reason.is_empty() && !inserts_only {
        return Some(request.reason.clone());
    }
    let renamed = |column: &GridEditColumn| column.result_name != column.name;
    (request.object_read_only && request.columns.iter().any(renamed))
        .then(|| "Result columns do not match table metadata.".into())
}

pub fn grid_row_editability<D>(
    request: &GridEditRequest<D>,
    keyed: bool,
    unresolved: impl Fn(&Value) -> bool,
) -> GridEditability {
    let width = request.columns.len();
    let mut result = grid_not_editable(request);
    let invalid_name =
        |column: &GridEditColumn| column.name.len() > 1024 * 1024 || column.name.contains('\0');
    if request.columns.iter().any(invalid_name) || !grid_edit_shaped(request) {
        return result;
    }
    if let Some(reason) = refusal(request) {
        result.reason = Some(reason);
        return result;
    }
    let mut keyed = keyed && request.columns.iter().any(|column| column.key);
    let editability = result.editable.iter_mut().zip(&mut result.insert_editable);
    let opaque_column = |index| {
        let mut values = request.rows.iter().filter_map(|row| row.current.get(index));
        values.any(opaque)
    };
    let columns = request.columns.iter().zip((0..width).map(opaque_column));
    for ((column, opaque_column), (editable, insert_editable)) in columns.zip(editability) {
        let eligible = !opaque_column && !column.name.is_empty() && !column.generated;
        *insert_editable = eligible;
        *editable = eligible && !column.key;
        if column.key && opaque_column {
            keyed = false;
        }
    }
    if request
        .rows
        .iter()
        .flat_map(|row| &row.current)
        .any(unresolved)
    {
        keyed = false;
        result.reason = Some(
            "Binary or deferred original values prevent safe conflict checks; inserts remain available."
                .into(),
        );
    }
    if !keyed {
        result.editable.fill(false);
    }
    result.can_insert = true;
    result.can_delete = keyed;
    result
}

pub const INSERTS_ONLY: &str = "Existing rows cannot be changed here, because the table has no unique row key. You can add rows.";

pub fn inserts_allowed(reason: &str) -> bool {
    reason.is_empty() || reason == INSERTS_ONLY
}

pub(crate) fn identifier_delimiter(driver: GridEditDriver) -> char {
    if driver == GridEditDriver::Mysql {
        '`'
    } else {
        '"'
    }
}

fn identifier_escapes(driver: GridEditDriver) -> bool {
    driver == GridEditDriver::ClickHouse
}

pub(crate) fn valid_qualified(name: &str, driver: GridEditDriver) -> bool {
    let delimiter = identifier_delimiter(driver) as u8;
    if name.is_empty() || name.len() > 1024 * 1024 || name.contains('\0') {
        return false;
    }
    let bytes = name.as_bytes();
    let mut position = 0;
    loop {
        if bytes.get(position) != Some(&delimiter) {
            return false;
        }
        let start = position + 1;
        let Some(end) = quoted_end(bytes, start, driver).filter(|end| *end > start) else {
            return false;
        };
        match bytes.get(end + 1) {
            None => return true,
            Some(b'.') => position = end + 2,
            Some(_) => return false,
        }
    }
}

fn quoted_end(bytes: &[u8], start: usize, driver: GridEditDriver) -> Option<usize> {
    let delimiter = identifier_delimiter(driver) as u8;
    let mut position = start;
    loop {
        match bytes.get(position)? {
            b'\\' if identifier_escapes(driver) => position += 2,
            byte if *byte == delimiter && bytes.get(position + 1) == Some(&delimiter) => {
                position += 2;
            }
            byte if *byte == delimiter => return Some(position),
            _ => position += 1,
        }
    }
}

pub(crate) fn quoted(name: &str, driver: GridEditDriver) -> Result<String, GridEditError> {
    if name.is_empty() || name.len() > 1024 * 1024 || name.contains('\0') {
        return Err(GridEditError::InvalidIdentifier);
    }
    let delimiter = identifier_delimiter(driver);
    let doubled = name.replace(delimiter, &format!("{delimiter}{delimiter}"));
    let escaped = if identifier_escapes(driver) {
        doubled.replace('\\', "\\\\")
    } else {
        doubled
    };
    Ok(format!("{delimiter}{escaped}{delimiter}"))
}

fn single_precision(column: &GridEditColumn) -> bool {
    column
        .database_type
        .to_ascii_lowercase()
        .starts_with("float")
}

fn mysql_bits(driver: GridEditDriver, value: &Value, column: &GridEditColumn) -> bool {
    driver == GridEditDriver::Mysql
        && *value != Value::Null
        && column.database_type.to_ascii_lowercase().starts_with("bit")
}

fn push_param(
    statement: &mut EditStatement,
    parameter_types: &mut Vec<String>,
    value: &Value,
    column: &GridEditColumn,
    driver: GridEditDriver,
) -> Result<String, GridEditError> {
    match value {
        Value::Deferred { .. } | Value::DeferredFallback { .. } => {
            return Err(GridEditError::DeferredParameter);
        }
        Value::FallbackText { .. } | Value::Unavailable { .. } => {
            return Err(GridEditError::OpaqueParameter);
        }
        Value::Binary(bytes) if bytes.len() > crate::MAX_GRID_BINARY_BYTES => {
            return Err(GridEditError::BinaryReviewLimit);
        }
        Value::Null if driver == GridEditDriver::SqlServer => return Ok("NULL".into()),
        _ if !integer_fits(driver, &column.database_type, value) => {
            return Err(GridEditError::IntegerRange);
        }
        _ => {}
    }
    let bound = match value {
        Value::Text(text) => typed_text(text.clone(), &column.database_type),
        Value::Real(real) if driver == GridEditDriver::Mysql && single_precision(column) => {
            Value::Real(f64::from(*real as f32))
        }
        _ => value.clone(),
    };
    let bits = mysql_bits(driver, &bound, column);
    statement.params.push(bound);
    parameter_types.push(column.database_type.clone());
    let placeholder = placeholder(driver, statement.params.len());
    Ok(if bits {
        format!("CAST(CAST({placeholder} AS CHAR) AS UNSIGNED)")
    } else {
        placeholder
    })
}

pub(crate) fn typed_text(text: String, database_type: &str) -> Value {
    let kind = database_type.to_ascii_lowercase();
    if kind.starts_with("numeric") || kind.starts_with("decimal") {
        Value::Decimal(text)
    } else if kind == "date" {
        Value::Date(text)
    } else if kind == "time" || kind == "timetz" || kind.starts_with("time ") {
        Value::Time(text)
    } else if kind.starts_with("timestamp") {
        Value::Timestamp(text)
    } else if kind == "uuid" {
        Value::Uuid(text)
    } else if kind == "json" || kind == "jsonb" {
        Value::Json(text)
    } else {
        Value::Text(text)
    }
}

pub(crate) fn placeholder(driver: GridEditDriver, position: usize) -> String {
    match driver {
        GridEditDriver::Postgres | GridEditDriver::Duckdb => format!("${position}"),
        GridEditDriver::SqlServer => format!("@P{position}"),
        _ => "?".into(),
    }
}

fn null_safe_equal(driver: GridEditDriver) -> Result<&'static str, GridEditError> {
    match driver {
        GridEditDriver::Sqlite => Ok(" IS "),
        GridEditDriver::Postgres | GridEditDriver::Duckdb | GridEditDriver::ClickHouse => {
            Ok(" IS NOT DISTINCT FROM ")
        }
        GridEditDriver::Mysql => Ok(" <=> "),
        GridEditDriver::SqlServer => Ok(" = "),
        GridEditDriver::Oracle => Err(GridEditError::DriverUnsupported),
    }
}

fn cell_expression(driver: GridEditDriver, expression: GridCellExpression) -> &'static str {
    match (driver, expression) {
        (GridEditDriver::SqlServer, GridCellExpression::CurrentDate)
        | (GridEditDriver::SqlServer, GridCellExpression::CurrentTime) => {
            GridCellExpression::CurrentTimestamp.sql()
        }
        (GridEditDriver::ClickHouse, GridCellExpression::CurrentTime) => "CAST(now() AS Time)",
        _ => expression.sql(),
    }
}

fn insert_defaults(
    request: &GridEditRequest,
    eligibility: &GridEditability,
) -> Result<String, GridEditError> {
    let table = &request.qualified_name;
    match request.driver {
        GridEditDriver::Mysql => Ok(format!("INSERT INTO {table} () VALUES ()")),
        GridEditDriver::ClickHouse => {
            let (column, _) = request
                .columns
                .iter()
                .zip(&eligibility.insert_editable)
                .find(|(_, editable)| **editable)
                .ok_or(GridEditError::ColumnNotEditable)?;
            let name = quoted(&column.name, request.driver)?;
            Ok(format!("INSERT INTO {table} ({name}) VALUES (DEFAULT)"))
        }
        _ => Ok(format!("INSERT INTO {table} DEFAULT VALUES")),
    }
}

fn predicate(
    driver: GridEditDriver,
    value: &Value,
    database_type: &str,
    name: &str,
    placeholder: &str,
) -> Result<String, GridEditError> {
    let operator = null_safe_equal(driver)?;
    Ok(match (driver, value) {
        (GridEditDriver::SqlServer, Value::Null) => format!("{name} IS NULL"),
        (GridEditDriver::SqlServer, _) => crate::tsql::matches(name, database_type, placeholder)?,
        (GridEditDriver::Postgres, _) if !comparable_postgres_type(database_type) => {
            format!("{name}::text{operator}{placeholder}::text")
        }
        (GridEditDriver::Mysql, Value::Json(_) | Value::Text(_))
            if database_type.eq_ignore_ascii_case("json") =>
        {
            format!("{name}{operator}CAST({placeholder} AS JSON)")
        }
        _ => format!("{name}{operator}{placeholder}"),
    })
}

fn cell<T>(values: &[T], column: usize) -> Result<&T, GridEditError> {
    values.get(column).ok_or(GridEditError::InvalidShape)
}

pub fn plan_grid_edits(request: &GridEditRequest) -> Result<GridEditPlan, GridEditError> {
    null_safe_equal(request.driver)?;
    if !grid_edit_shaped(request) {
        return Err(GridEditError::InvalidShape);
    }
    if !valid_qualified(&request.qualified_name, request.driver)
        || request
            .columns
            .iter()
            .any(|column| column.name.len() > 1024 * 1024 || column.name.contains('\0'))
    {
        return Err(GridEditError::InvalidIdentifier);
    }
    let eligibility = grid_editability(request);
    if !eligibility.can_insert {
        return Err(GridEditError::UnsupportedTarget);
    }
    let mut plan = GridEditPlan::default();
    for row in &request.rows {
        if row.inserted && row.deleted {
            continue;
        }
        if !row.inserted && !row.deleted && !row.touched.iter().any(|touched| *touched) {
            continue;
        }
        let mut statement = EditStatement {
            sql: String::new(),
            params: vec![],
            expected_rows: (!row.inserted).then_some(1),
        };
        let mut parameter_types = Vec::new();
        if row.inserted {
            let mut names = Vec::new();
            let mut values = Vec::new();
            for (index, column) in request.columns.iter().enumerate() {
                let expression = row.expressions.get(index).copied().flatten();
                if !*cell(&row.touched, index)?
                    || column.generated
                    || expression == Some(GridCellExpression::Default)
                {
                    continue;
                }
                if !*cell(&eligibility.insert_editable, index)? {
                    return Err(GridEditError::ColumnNotEditable);
                }
                names.push(quoted(&column.name, request.driver)?);
                values.push(match expression {
                    Some(expression) => cell_expression(request.driver, expression).to_owned(),
                    None => push_param(
                        &mut statement,
                        &mut parameter_types,
                        cell(&row.current, index)?,
                        column,
                        request.driver,
                    )?,
                });
            }
            statement.sql = if names.is_empty() {
                insert_defaults(request, &eligibility)?
            } else {
                format!(
                    "INSERT INTO {} ({}) VALUES ({})",
                    request.qualified_name,
                    names.join(", "),
                    values.join(", ")
                )
            };
        } else {
            if !eligibility.can_delete {
                return Err(GridEditError::UnsupportedTarget);
            }
            let mut assignments = Vec::new();
            if !row.deleted {
                for (index, column) in request.columns.iter().enumerate() {
                    if !*cell(&row.touched, index)? {
                        continue;
                    }
                    if !*cell(&eligibility.editable, index)? {
                        return Err(GridEditError::ColumnNotEditable);
                    }
                    let placeholder = match row.expressions.get(index).copied().flatten() {
                        Some(GridCellExpression::Default)
                            if request.driver == GridEditDriver::Sqlite =>
                        {
                            return Err(GridEditError::DefaultUnsupported);
                        }
                        Some(expression) => cell_expression(request.driver, expression).to_owned(),
                        None => push_param(
                            &mut statement,
                            &mut parameter_types,
                            cell(&row.current, index)?,
                            column,
                            request.driver,
                        )?,
                    };
                    assignments.push(format!(
                        "{} = {placeholder}",
                        quoted(&column.name, request.driver)?
                    ));
                }
            }
            if assignments.is_empty() && !row.deleted {
                continue;
            }
            let mut predicates = Vec::new();
            for (index, column) in request.columns.iter().enumerate() {
                if column.name.is_empty() {
                    continue;
                }
                match cell(&row.original, index)? {
                    Value::Deferred { .. } | Value::DeferredFallback { .. } | Value::Binary(_) => {
                        return Err(GridEditError::UnsafeOriginal);
                    }
                    Value::FallbackText { .. } | Value::Unavailable { .. } => {
                        if row.deleted || column.key {
                            return Err(GridEditError::OpaqueMatch);
                        }
                        continue;
                    }
                    value => {
                        let placeholder = push_param(
                            &mut statement,
                            &mut parameter_types,
                            value,
                            column,
                            request.driver,
                        )?;
                        let name = quoted(&column.name, request.driver)?;
                        predicates.push(predicate(
                            request.driver,
                            value,
                            &column.database_type,
                            &name,
                            &placeholder,
                        )?);
                    }
                }
            }
            if predicates.is_empty() {
                return Err(GridEditError::OpaqueMatch);
            }
            statement.sql = if row.deleted {
                format!(
                    "DELETE FROM {} WHERE {}",
                    request.qualified_name,
                    predicates.join(" AND ")
                )
            } else {
                format!(
                    "UPDATE {} SET {} WHERE {}",
                    request.qualified_name,
                    assignments.join(", "),
                    predicates.join(" AND ")
                )
            };
        }
        plan.statements.push(PlannedGridEdit {
            statement,
            parameter_types,
        });
    }
    if plan.statements.is_empty() {
        return Err(GridEditError::NoStatements);
    }
    Ok(plan)
}

fn review_literal(kind: &str, text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("{kind} \"{escaped}\"")
}

fn review_value(value: &Value) -> String {
    match value {
        Value::Null => "NULL".into(),
        Value::Bool(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => crate::real_text(*value),
        Value::Decimal(text) => text.clone(),
        Value::Text(text) => review_literal("text", text),
        Value::Date(text) => review_literal("date", text),
        Value::Time(text) => review_literal("time", text),
        Value::Timestamp(text) => review_literal("timestamp", text),
        Value::Uuid(text) => review_literal("uuid", text),
        Value::Json(text) => review_literal("json", text),
        Value::Binary(bytes) => {
            let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("binary 0x{hex} ({} bytes)", bytes.len())
        }
        _ => "unavailable".into(),
    }
}

fn parameter_lines(params: &[Value], prefix: &str) -> String {
    let width = format!("Value {}", params.len()).len();
    params
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let label = format!("Value {}", index + 1);
            format!("{prefix}{label:<width$} = {}\n", review_value(value))
        })
        .collect()
}

pub fn review_text(plan: &GridEditPlan) -> String {
    plan.statements
        .iter()
        .map(|planned| {
            format!(
                "{}\n{}",
                planned.statement.sql,
                parameter_lines(&planned.statement.params, "  ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn grid_edit_history<D>(
    request: &GridEditRequest<D>,
    plan: &GridEditPlan,
    line_comment: &str,
) -> String {
    let mut history = String::new();
    let originals = request
        .rows
        .iter()
        .filter(|row| !row.inserted && (row.deleted || row.touched.contains(&true)));
    for (index, row) in originals.enumerate() {
        if index == 0 {
            history.push_str(&format!(
                "{line_comment} Original rows before the change:\n"
            ));
        }
        let cells: Vec<String> = request
            .columns
            .iter()
            .zip(&row.original)
            .map(|(column, value)| format!("{} = {}", column.name, review_value(value)))
            .collect();
        history.push_str(&format!("{line_comment} {}\n", cells.join(", ")));
    }
    if !history.is_empty() {
        history.push('\n');
    }
    for planned in &plan.statements {
        history.push_str(&planned.statement.sql);
        history.push('\n');
        history.push_str(&parameter_lines(
            &planned.statement.params,
            &format!("{line_comment} "),
        ));
    }
    history
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridCellKind {
    Value,
    Binary,
    Deferred,
    FallbackText,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridCellKindPolicy {
    pub inline_editable: bool,
    pub blocks_row_delete: bool,
    pub blocks_row_duplicate: bool,
    pub duplicate_requires_load: bool,
}
impl GridCellKind {
    pub fn policy(self) -> GridCellKindPolicy {
        let partial = matches!(self, Self::FallbackText | Self::Unavailable);
        GridCellKindPolicy {
            inline_editable: self == Self::Value,
            blocks_row_delete: partial,
            blocks_row_duplicate: partial,
            duplicate_requires_load: self == Self::Deferred,
        }
    }
}
pub fn grid_row_insert_error(rows: usize) -> Option<&'static str> {
    (rows >= crate::MAX_PAGE_SIZE as usize)
        .then_some("The visible page already has the maximum number of rows.")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridRowDuplicate {
    pub can_insert: bool,
    pub rows: usize,
    pub has_partial_value: bool,
    pub has_unloaded_value: bool,
    pub needed_bytes: u64,
    pub free_bytes: u64,
}

pub fn grid_row_duplicate_error(facts: &GridRowDuplicate) -> Option<&'static str> {
    if !facts.can_insert {
        Some("This result cannot insert a duplicate row.")
    } else if let Some(error) = grid_row_insert_error(facts.rows) {
        Some(error)
    } else if facts.has_partial_value {
        Some("Rows with fallback or unavailable values cannot be duplicated.")
    } else if facts.has_unloaded_value {
        Some("Load a complete value before duplicating this row.")
    } else if facts.needed_bytes > facts.free_bytes {
        Some("Duplicating this row would exceed the result grid memory limit.")
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEditRefusal {
    CellClosed,
    ResultChanged,
    ValueTooLarge,
    ValuesTooLarge,
    OutOfMemory,
}

impl GridEditRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::CellClosed => {
                "This cell is no longer editable. Close the editor and reopen an eligible cell."
            }
            Self::ResultChanged => "This cell is no longer editable. Cancel and reload the result.",
            Self::ValueTooLarge => {
                "This value exceeds the remaining edit memory budget. Shorten the value or discard other staged edits."
            }
            Self::ValuesTooLarge => {
                "These values exceed the remaining edit memory budget. Change fewer cells or discard other staged edits."
            }
            Self::OutOfMemory => {
                "There is not enough memory to edit this value. Shorten the value and try again."
            }
        }
    }
}

pub fn grid_cell_locked_error(row: u64, column: &str) -> String {
    format!(
        "Row {}, column {column} cannot be edited.",
        row.saturating_add(1)
    )
}
