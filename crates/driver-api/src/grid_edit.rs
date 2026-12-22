use crate::{EditStatement, GridCellExpression, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEditDriver {
    Sqlite,
    Postgres,
    Mysql,
    Oracle,
    SqlServer,
    Duckdb,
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
pub struct GridEditRequest {
    pub driver: GridEditDriver,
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

fn shaped(request: &GridEditRequest) -> bool {
    let width = request.columns.len();
    width > 0
        && request.rows.iter().all(|row| {
            row.current.len() == width
                && row.touched.len() == width
                && (row.expressions.is_empty() || row.expressions.len() == width)
                && (row.inserted || row.original.len() == width)
        })
}

pub fn grid_editability(request: &GridEditRequest) -> GridEditability {
    let width = request.columns.len();
    let mut result = GridEditability {
        editable: vec![false; width],
        insert_editable: vec![false; width],
        key_columns: request.columns.iter().map(|column| column.key).collect(),
        ..Default::default()
    };
    if let Err(error) = null_safe_equal(request.driver) {
        result.reason = Some(error.to_string());
        return result;
    }
    let valid_style = match request.driver {
        GridEditDriver::Postgres | GridEditDriver::Duckdb => request.parameter_style == "$",
        GridEditDriver::Sqlite | GridEditDriver::Mysql => request.parameter_style == "?",
        GridEditDriver::SqlServer => request.parameter_style == "@P",
        GridEditDriver::Oracle => false,
    };
    let delimiter = identifier_delimiter(request.driver) as u8;
    if !valid_qualified(&request.qualified_name, delimiter)
        || request
            .columns
            .iter()
            .any(|column| column.name.len() > 1024 * 1024 || column.name.contains('\0'))
        || !valid_style
        || !shaped(request)
    {
        return result;
    }
    if !request.reason.is_empty() && !(request.object_read_only && inserts_allowed(&request.reason))
    {
        result.reason = Some(request.reason.clone());
        return result;
    }
    if request.object_read_only
        && request
            .columns
            .iter()
            .any(|column| column.result_name != column.name)
    {
        result.reason = Some("Result columns do not match table metadata.".into());
        return result;
    }
    let mut keyed = request.columns.iter().any(|column| column.key);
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

pub fn inserts_allowed(reason: &str) -> bool {
    reason.is_empty() || reason.to_ascii_lowercase().contains("inserts only")
}

pub(crate) fn identifier_delimiter(driver: GridEditDriver) -> char {
    if driver == GridEditDriver::Mysql {
        '`'
    } else {
        '"'
    }
}

pub(crate) fn valid_qualified(name: &str, delimiter: u8) -> bool {
    if name.is_empty() || name.len() > 1024 * 1024 || name.contains('\0') {
        return false;
    }
    let bytes = name.as_bytes();
    let mut position = 0;
    loop {
        if bytes.get(position) != Some(&delimiter) {
            return false;
        }
        position += 1;
        let start = position;
        loop {
            match bytes.get(position) {
                None => return false,
                Some(byte) if *byte == delimiter && bytes.get(position + 1) == Some(&delimiter) => {
                    position += 2;
                }
                Some(byte) if *byte == delimiter => {
                    if position == start {
                        return false;
                    }
                    position += 1;
                    break;
                }
                Some(_) => position += 1,
            }
        }
        if position == bytes.len() {
            return true;
        }
        if bytes.get(position) != Some(&b'.') {
            return false;
        }
        position += 1;
    }
}

pub(crate) fn quoted(name: &str, delimiter: char) -> Result<String, GridEditError> {
    if name.is_empty() || name.len() > 1024 * 1024 || name.contains('\0') {
        return Err(GridEditError::InvalidIdentifier);
    }
    Ok(format!(
        "{delimiter}{}{delimiter}",
        name.replace(delimiter, &format!("{delimiter}{delimiter}"))
    ))
}

fn single_precision(column: &GridEditColumn) -> bool {
    column
        .database_type
        .to_ascii_lowercase()
        .starts_with("float")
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
        _ => {}
    }
    let bound = match value {
        Value::Text(text) => typed_text(text.clone(), &column.database_type),
        Value::Real(real) if driver == GridEditDriver::Mysql && single_precision(column) => {
            Value::Real(f64::from(*real as f32))
        }
        _ => value.clone(),
    };
    let mysql_bits = driver == GridEditDriver::Mysql
        && bound != Value::Null
        && column.database_type.to_ascii_lowercase().starts_with("bit");
    statement.params.push(bound);
    parameter_types.push(column.database_type.clone());
    let placeholder = placeholder(driver, statement.params.len());
    Ok(if mysql_bits {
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
        GridEditDriver::Postgres | GridEditDriver::Duckdb => Ok(" IS NOT DISTINCT FROM "),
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
        _ => expression.sql(),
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
    if !shaped(request) {
        return Err(GridEditError::InvalidShape);
    }
    let delimiter = identifier_delimiter(request.driver);
    if !valid_qualified(&request.qualified_name, delimiter as u8)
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
                names.push(quoted(&column.name, delimiter)?);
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
                if request.driver == GridEditDriver::Mysql {
                    format!("INSERT INTO {} () VALUES ()", request.qualified_name)
                } else {
                    format!("INSERT INTO {} DEFAULT VALUES", request.qualified_name)
                }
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
                        quoted(&column.name, delimiter)?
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
                        let name = quoted(&column.name, delimiter)?;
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
    let width = format!("${}", params.len()).len();
    params
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let label = format!("${}", index + 1);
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

pub fn grid_edit_history(request: &GridEditRequest, plan: &GridEditPlan) -> String {
    let mut history = String::new();
    let originals = request
        .rows
        .iter()
        .filter(|row| !row.inserted && (row.deleted || row.touched.contains(&true)));
    for (index, row) in originals.enumerate() {
        if index == 0 {
            history.push_str("-- Original rows before the change:\n");
        }
        let cells: Vec<String> = request
            .columns
            .iter()
            .zip(&row.original)
            .map(|(column, value)| format!("{} = {}", column.name, review_value(value)))
            .collect();
        history.push_str(&format!("-- {}\n", cells.join(", ")));
    }
    if !history.is_empty() {
        history.push('\n');
    }
    for planned in &plan.statements {
        history.push_str(&planned.statement.sql);
        history.push('\n');
        history.push_str(&parameter_lines(&planned.statement.params, "-- "));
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
