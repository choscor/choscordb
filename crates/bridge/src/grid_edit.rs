use crate::{convert, ffi};
use choscordb_driver_api::{
    GridCellExpression, GridEditColumn, GridEditDriver, GridEditError, GridEditPlan,
    GridEditRequest, GridEditRow, GridEditability, NosqlEngine, SetValueKind, SetValueOutcome,
    grid_edit_history, grid_editability, grid_set_value, grid_undo_request, plan_grid_edits,
    review_text,
};
use choscordb_sql_language::{
    SqlDialect, nosql_editability, nosql_set_value, nosql_temporal_kind, plan_nosql_edits,
};

enum Editor {
    Relational(GridEditDriver),
    Nosql(NosqlEngine),
}

impl Editor {
    fn of(driver: &str) -> Result<Self, GridEditError> {
        match NosqlEngine::from_id(driver) {
            Some(engine) => Ok(Self::Nosql(engine)),
            None => grid_driver(driver).map(Self::Relational),
        }
    }
}

pub(crate) fn grid_driver(name: &str) -> Result<GridEditDriver, GridEditError> {
    GridEditDriver::from_id(name).ok_or(GridEditError::UnsupportedTarget)
}

pub fn grid_binary_column_policy(database_type: &str) -> bool {
    choscordb_driver_api::grid_binary_column(database_type)
}

pub fn grid_temporal_kind_policy(driver: &str, database_type: &str) -> String {
    let kind = match NosqlEngine::from_id(driver) {
        Some(engine) => nosql_temporal_kind(engine, database_type),
        None => choscordb_driver_api::GridTemporalKind::of(database_type),
    };
    kind.map_or("", |kind| kind.code()).into()
}

pub fn grid_temporal_text_policy(
    kind: &str,
    picked: ffi::GridDateTimeDto,
) -> ffi::GridTemporalTextDto {
    let text = choscordb_driver_api::GridTemporalKind::from_code(kind).and_then(|kind| {
        kind.text(
            (picked.year, picked.month, picked.day),
            (picked.hour, picked.minute, picked.second),
        )
    });
    match text {
        Some(text) => ffi::GridTemporalTextDto {
            text,
            error: String::new(),
        },
        None => ffi::GridTemporalTextDto {
            text: String::new(),
            error: "The picked date or time is invalid.".into(),
        },
    }
}

pub fn set_value_kinds(driver: &str) -> Vec<ffi::CodeLabelDto> {
    SetValueKind::ALL
        .into_iter()
        .map(|kind| ffi::CodeLabelDto {
            code: kind.code().into(),
            label: kind.label(driver).into(),
        })
        .collect()
}

pub fn grid_set_value_policy(request: ffi::GridSetValueRequestDto) -> ffi::GridSetValueDto {
    let outcome = SetValueKind::from_code(&request.kind)
        .ok_or_else(|| "Unknown set value choice".to_string())
        .and_then(|kind| {
            let nullable = request.nullable_known.then_some(request.nullable);
            let (kind_of, inserted) = (&request.database_type, request.inserted);
            match Editor::of(&request.driver).map_err(|error| error.to_string())? {
                Editor::Relational(driver) => {
                    grid_set_value(kind, driver, kind_of, inserted, nullable)
                }
                Editor::Nosql(engine) => nosql_set_value(kind, engine, kind_of, inserted, nullable),
            }
            .map_err(|error| error.to_string())
        });
    match outcome {
        Ok(SetValueOutcome::Null) => ffi::GridSetValueDto {
            outcome: "null".into(),
            ..Default::default()
        },
        Ok(SetValueOutcome::Text(text)) => ffi::GridSetValueDto {
            outcome: "text".into(),
            text,
            ..Default::default()
        },
        Ok(SetValueOutcome::Expression(expression)) => ffi::GridSetValueDto {
            outcome: "expression".into(),
            expression: expression.sql().into(),
            text: match expression {
                GridCellExpression::Default => SetValueKind::Default.label(&request.driver),
                _ => expression.sql(),
            }
            .into(),
            ..Default::default()
        },
        Ok(SetValueOutcome::Omit) => ffi::GridSetValueDto {
            outcome: "omit".into(),
            ..Default::default()
        },
        Err(error) => ffi::GridSetValueDto {
            error,
            ..Default::default()
        },
    }
}

fn edit_row(row: ffi::GridEditRowDto) -> Result<GridEditRow, GridEditError> {
    Ok(GridEditRow {
        current: row
            .current
            .into_iter()
            .map(|cell| convert::value(cell).map_err(|_| GridEditError::InvalidShape))
            .collect::<Result<_, _>>()?,
        original: row
            .original
            .into_iter()
            .map(|cell| convert::value(cell).map_err(|_| GridEditError::InvalidShape))
            .collect::<Result<_, _>>()?,
        touched: row.touched.into_iter().map(|value| value != 0).collect(),
        expressions: row
            .expressions
            .iter()
            .map(|sql| {
                if sql.is_empty() {
                    Ok(None)
                } else {
                    GridCellExpression::from_sql(sql)
                        .map(Some)
                        .ok_or(GridEditError::InvalidShape)
                }
            })
            .collect::<Result<_, _>>()?,
        inserted: row.inserted,
        deleted: row.deleted,
    })
}

fn request<D>(
    driver: D,
    source: ffi::GridEditRequestDto,
) -> Result<GridEditRequest<D>, GridEditError> {
    let columns = source
        .columns
        .into_iter()
        .map(|column| GridEditColumn {
            name: column.name,
            result_name: column.result_name,
            database_type: column.database_type,
            key: column.key,
            generated: column.generated,
            enum_source_column: column.enum_source_column,
            enum_choices: column.enum_choices,
        })
        .collect();
    let rows = source
        .rows
        .into_iter()
        .map(edit_row)
        .collect::<Result<_, GridEditError>>()?;
    Ok(GridEditRequest {
        driver,
        qualified_name: source.qualified_name,
        parameter_style: source.parameter_style,
        reason: source.reason,
        object_read_only: source.object_read_only,
        columns,
        rows,
    })
}

fn flags(values: Vec<bool>) -> Vec<u8> {
    values.into_iter().map(u8::from).collect()
}

pub fn grid_cell_kind_policies() -> Vec<ffi::GridCellKindPolicyDto> {
    use choscordb_driver_api::GridCellKind as Kind;
    [
        (Kind::Value, ffi::GridCellKind::Value),
        (Kind::Binary, ffi::GridCellKind::Binary),
        (Kind::Deferred, ffi::GridCellKind::Deferred),
        (Kind::FallbackText, ffi::GridCellKind::FallbackText),
        (Kind::Unavailable, ffi::GridCellKind::Unavailable),
    ]
    .into_iter()
    .map(|(kind, dto)| {
        let policy = kind.policy();
        ffi::GridCellKindPolicyDto {
            kind: dto,
            inline_editable: policy.inline_editable,
            blocks_row_delete: policy.blocks_row_delete,
            blocks_row_duplicate: policy.blocks_row_duplicate,
            duplicate_requires_load: policy.duplicate_requires_load,
        }
    })
    .collect()
}
pub fn grid_row_insert_error_policy(rows: u32) -> String {
    choscordb_driver_api::grid_row_insert_error(rows as usize)
        .unwrap_or_default()
        .into()
}
fn editability(source: ffi::GridEditRequestDto) -> Result<GridEditability, GridEditError> {
    Ok(match Editor::of(&source.driver)? {
        Editor::Relational(driver) => grid_editability(&request(driver, source)?),
        Editor::Nosql(engine) => nosql_editability(&request(engine, source)?),
    })
}

fn planned<D>(
    request: &GridEditRequest<D>,
    dialect: SqlDialect,
    plan: Result<GridEditPlan, GridEditError>,
) -> Result<(String, GridEditPlan), GridEditError> {
    let plan = plan?;
    let history = grid_edit_history(request, &plan, dialect.line_comment());
    Ok((history, plan))
}

fn undo_plan(source: ffi::GridEditRequestDto) -> Result<(String, GridEditPlan), GridEditError> {
    match Editor::of(&source.driver)? {
        Editor::Relational(driver) => {
            let request = grid_undo_request(&request(driver, source)?)?;
            planned(&request, SqlDialect::Standard, plan_grid_edits(&request))
        }
        Editor::Nosql(engine) => {
            let request = grid_undo_request(&request(engine, source)?)?;
            planned(&request, engine.into(), plan_nosql_edits(&request))
        }
    }
}

fn edit_plan(source: ffi::GridEditRequestDto) -> Result<(String, GridEditPlan), GridEditError> {
    match Editor::of(&source.driver)? {
        Editor::Relational(driver) => {
            let request = request(driver, source)?;
            planned(&request, SqlDialect::Standard, plan_grid_edits(&request))
        }
        Editor::Nosql(engine) => {
            let request = request(engine, source)?;
            planned(&request, engine.into(), plan_nosql_edits(&request))
        }
    }
}

pub fn grid_editability_policy(source: ffi::GridEditRequestDto) -> ffi::GridEditabilityDto {
    let Ok(result) = editability(source) else {
        return ffi::GridEditabilityDto::default();
    };
    ffi::GridEditabilityDto {
        editable: flags(result.editable),
        insert_editable: flags(result.insert_editable),
        key_columns: flags(result.key_columns),
        can_insert: result.can_insert,
        can_delete: result.can_delete,
        reason: result.reason.unwrap_or_default(),
    }
}

pub fn plan_grid_edits_policy(source: ffi::GridEditRequestDto) -> ffi::GridEditPlanDto {
    plan_dto(edit_plan(source))
}

pub fn plan_grid_undo_policy(source: ffi::GridEditRequestDto) -> ffi::GridEditPlanDto {
    plan_dto(undo_plan(source))
}

fn plan_dto(plan: Result<(String, GridEditPlan), GridEditError>) -> ffi::GridEditPlanDto {
    match plan {
        Ok((history, plan)) => ffi::GridEditPlanDto {
            review: review_text(&plan),
            history,
            statements: plan
                .statements
                .into_iter()
                .map(|planned| ffi::PlannedGridEditDto {
                    statement: ffi::EditStatementDto {
                        sql: planned.statement.sql,
                        params: planned
                            .statement
                            .params
                            .into_iter()
                            .map(convert::cell)
                            .collect(),
                        has_expected_rows: planned.statement.expected_rows.is_some(),
                        expected_rows: planned.statement.expected_rows.unwrap_or_default(),
                    },
                    parameter_types: planned.parameter_types,
                })
                .collect(),
            error: String::new(),
        },
        Err(error) => ffi::GridEditPlanDto {
            error: error.to_string(),
            ..Default::default()
        },
    }
}

pub fn grid_paste_plan(
    text: &str,
    top: u32,
    left: u32,
    rows: u32,
    columns: u32,
    grid_rows: u32,
    grid_columns: u32,
) -> ffi::GridPastePlanDto {
    let selection = choscordb_core::GridRect {
        top,
        left,
        rows,
        columns,
    };
    match choscordb_core::plan_grid_paste(text, selection, grid_rows, grid_columns) {
        Ok(cells) => ffi::GridPastePlanDto {
            error: String::new(),
            rows: cells.iter().map(|cell| cell.row).collect(),
            columns: cells.iter().map(|cell| cell.column).collect(),
            texts: cells.into_iter().map(|cell| cell.text).collect(),
        },
        Err(error) => ffi::GridPastePlanDto {
            error,
            rows: Vec::new(),
            columns: Vec::new(),
            texts: Vec::new(),
        },
    }
}
