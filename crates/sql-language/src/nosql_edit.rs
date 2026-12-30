use crate::templates::object_path;
use choscordb_driver_api::{
    EditStatement, GridEditColumn, GridEditError, GridEditPlan, GridEditRequest, GridEditRow,
    GridEditability, GridTemporalKind, NosqlEngine, PlannedGridEdit, SetValueError, SetValueKind,
    SetValueOutcome, Value, grid_not_editable, grid_row_editability,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NosqlAction<'a> {
    Drop,
    Empty,
    Rename(&'a str),
    Read { limit: Option<u32> },
}

pub(crate) trait EditLanguage: Sync {
    fn edit(
        &self,
        target: &[String],
        columns: &[GridEditColumn],
        row: &GridEditRow,
    ) -> Result<Option<String>, GridEditError>;
    fn parse_value(&self, database_type: &str, text: &str) -> Result<Value, String>;
    fn date_time(&self, database_type: &str) -> Option<GridTemporalKind>;
    fn text_type(&self, database_type: &str) -> bool;
    fn renames_keys(&self) -> bool {
        false
    }
    fn action(
        &self,
        action: NosqlAction<'_>,
        view: bool,
        target: &[String],
    ) -> Result<String, &'static str>;
}

fn language(engine: NosqlEngine) -> &'static dyn EditLanguage {
    match engine {
        NosqlEngine::MongoDb => &crate::mongo::MongoShell,
        NosqlEngine::Redis | NosqlEngine::Valkey => &crate::redis::RedisCli,
        NosqlEngine::Cassandra | NosqlEngine::ScyllaDb => &crate::cql::Cql,
        NosqlEngine::InfluxDb => &crate::influx::InfluxQl,
        NosqlEngine::Elasticsearch => &crate::elastic::ElasticConsole,
        NosqlEngine::DynamoDb => &crate::partiql::PartiQl,
    }
}

pub fn nosql_action(
    engine: NosqlEngine,
    action: NosqlAction<'_>,
    view: bool,
    target: &[String],
) -> Result<String, &'static str> {
    language(engine).action(action, view, target)
}

fn deferred(value: &Value) -> bool {
    matches!(
        value,
        Value::Deferred { .. } | Value::DeferredFallback { .. }
    )
}

pub fn nosql_editability(request: &GridEditRequest<NosqlEngine>) -> GridEditability {
    if object_path(&request.qualified_name).is_err() {
        return GridEditability {
            reason: Some(request.reason.clone()).filter(|reason| !reason.is_empty()),
            ..grid_not_editable(request)
        };
    }
    let mut editability = grid_row_editability(request, true, deferred);
    if editability.can_delete && language(request.driver).renames_keys() {
        editability
            .editable
            .clone_from(&editability.insert_editable);
    }
    editability
}

fn changed(row: &GridEditRow) -> bool {
    match (row.inserted, row.deleted) {
        (true, deleted) => !deleted,
        (false, deleted) => deleted || row.touched.contains(&true),
    }
}

fn typed_cells(
    language: &dyn EditLanguage,
    columns: &[GridEditColumn],
    cells: &[Value],
) -> Vec<Value> {
    cells
        .iter()
        .enumerate()
        .map(|(index, cell)| match (cell, columns.get(index)) {
            (Value::Text(text), Some(column)) => language
                .parse_value(&column.database_type, text)
                .unwrap_or_else(|_| cell.clone()),
            _ => cell.clone(),
        })
        .collect()
}

fn typed_row(
    language: &dyn EditLanguage,
    columns: &[GridEditColumn],
    row: &GridEditRow,
) -> GridEditRow {
    GridEditRow {
        current: typed_cells(language, columns, &row.current),
        original: typed_cells(language, columns, &row.original),
        ..row.clone()
    }
}

pub fn plan_nosql_edits(
    request: &GridEditRequest<NosqlEngine>,
) -> Result<GridEditPlan, GridEditError> {
    let target =
        object_path(&request.qualified_name).map_err(|_| GridEditError::InvalidIdentifier)?;
    let editability = nosql_editability(request);
    if !editability.can_insert {
        return Err(GridEditError::UnsupportedTarget);
    }
    let language = language(request.driver);
    let mut plan = GridEditPlan::default();
    for row in request.rows.iter().filter(|row| changed(row)) {
        if !row.inserted && !editability.can_delete {
            return Err(GridEditError::UnsupportedTarget);
        }
        let allowed = if row.inserted {
            &editability.insert_editable
        } else {
            &editability.editable
        };
        let refused = |(touched, allowed): (&bool, &bool)| *touched && !allowed;
        if !row.deleted && row.touched.iter().zip(allowed).any(refused) {
            return Err(GridEditError::ColumnNotEditable);
        }
        let statement = language.edit(
            &target,
            &request.columns,
            &typed_row(language, &request.columns, row),
        )?;
        plan.statements
            .extend(statement.map(|text| PlannedGridEdit {
                statement: EditStatement {
                    sql: text,
                    params: Vec::new(),
                    expected_rows: Some(1),
                },
                parameter_types: Vec::new(),
            }));
    }
    if plan.statements.is_empty() {
        return Err(GridEditError::NoStatements);
    }
    Ok(plan)
}

pub fn parse_nosql_value(
    engine: NosqlEngine,
    database_type: &str,
    text: &str,
) -> Result<Value, String> {
    language(engine).parse_value(database_type, text)
}

pub fn nosql_temporal_kind(engine: NosqlEngine, database_type: &str) -> Option<GridTemporalKind> {
    language(engine).date_time(database_type)
}

pub fn nosql_set_value(
    kind: SetValueKind,
    engine: NosqlEngine,
    database_type: &str,
    inserted: bool,
    nullable: Option<bool>,
) -> Result<SetValueOutcome, SetValueError> {
    let language = language(engine);
    match kind {
        SetValueKind::Null if nullable == Some(false) => Err(SetValueError::NotNullable),
        SetValueKind::Null => Ok(SetValueOutcome::Null),
        SetValueKind::Default if inserted => Ok(SetValueOutcome::Omit),
        SetValueKind::Default => Ok(SetValueOutcome::Expression(
            choscordb_driver_api::GridCellExpression::Default,
        )),
        SetValueKind::Empty if language.text_type(database_type) => {
            Ok(SetValueOutcome::Text(String::new()))
        }
        SetValueKind::Empty => Err(SetValueError::NotText),
        SetValueKind::Now => language
            .date_time(database_type)
            .map(|kind| SetValueOutcome::Expression(kind.now()))
            .ok_or(SetValueError::NotTemporal),
    }
}
