use crate::{GridEditColumn, GridEditError, GridEditRequest, GridEditRow, Value};

fn unknown(column: &GridEditColumn) -> Value {
    Value::Unavailable {
        database_type: column.database_type.clone(),
        reason: "The database chose this value".into(),
    }
}

fn database_chose(row: &GridEditRow, index: usize) -> bool {
    row.expressions.get(index).copied().flatten().is_some()
        || (row.inserted && !row.touched.get(index).copied().unwrap_or_default())
}

fn added_value_unknown(row: &GridEditRow, columns: &[GridEditColumn]) -> bool {
    row.inserted
        && columns
            .iter()
            .enumerate()
            .any(|(index, column)| !column.name.is_empty() && database_chose(row, index))
}

fn stored(row: &GridEditRow, columns: &[GridEditColumn]) -> Vec<Value> {
    columns
        .iter()
        .enumerate()
        .zip(&row.current)
        .map(|((index, column), value)| {
            if database_chose(row, index) {
                unknown(column)
            } else {
                value.clone()
            }
        })
        .collect()
}

fn reversed(row: &GridEditRow, columns: &[GridEditColumn]) -> GridEditRow {
    let stored = stored(row, columns);
    if row.inserted {
        return GridEditRow {
            current: stored.clone(),
            original: stored,
            touched: vec![false; columns.len()],
            expressions: vec![],
            inserted: false,
            deleted: true,
        };
    }
    GridEditRow {
        current: row.original.clone(),
        original: if row.deleted { vec![] } else { stored },
        touched: if row.deleted {
            columns.iter().map(|column| !column.generated).collect()
        } else {
            row.touched.clone()
        },
        expressions: vec![],
        inserted: row.deleted,
        deleted: false,
    }
}

pub fn grid_undo_request<D: Clone>(
    request: &GridEditRequest<D>,
) -> Result<GridEditRequest<D>, GridEditError> {
    let changed: Vec<&GridEditRow> = request
        .rows
        .iter()
        .filter(|row| {
            row.inserted != row.deleted
                || (!row.inserted && !row.deleted && row.touched.contains(&true))
        })
        .collect();
    if changed
        .iter()
        .any(|row| added_value_unknown(row, &request.columns))
    {
        return Err(GridEditError::AddedValueUnknown);
    }
    let restores = changed.iter().any(|row| row.deleted);
    let partial = !request.object_read_only
        || request
            .columns
            .iter()
            .any(|column| column.name.is_empty() || (column.key && column.generated));
    if restores && partial {
        return Err(GridEditError::NotReversible);
    }
    Ok(GridEditRequest {
        driver: request.driver.clone(),
        qualified_name: request.qualified_name.clone(),
        parameter_style: request.parameter_style.clone(),
        reason: request.reason.clone(),
        object_read_only: request.object_read_only,
        columns: request.columns.clone(),
        rows: changed
            .into_iter()
            .rev()
            .map(|row| reversed(row, &request.columns))
            .collect(),
    })
}
