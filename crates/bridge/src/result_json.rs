use crate::{convert, ffi};
use choscordb_driver_api::{Column, Value};
use choscordb_result_store::{
    JsonViewError, JsonViewReadiness, JsonViewRow, json_cell_readiness, json_failure_readiness,
    json_page_readiness, json_row_readiness, json_view_error_message, render_json_cell,
    render_json_page, render_json_row,
};
use std::collections::BTreeMap;

fn column(source: ffi::ColumnDto) -> Column {
    Column {
        name: source.name,
        database_type: source.database_type,
        precision: source.has_precision.then_some(source.precision),
        scale: source.has_scale.then_some(source.scale),
        timezone: (!source.timezone.is_empty()).then_some(source.timezone),
        nullable: match source.nullability {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }
}

fn value(source: ffi::CellDto) -> Result<Value, JsonViewError> {
    convert::value(source).map_err(|_| JsonViewError::InvalidInput)
}

fn row(source: ffi::JsonViewRowDto) -> Result<JsonViewRow, JsonViewError> {
    Ok(JsonViewRow {
        cells: source
            .cells
            .into_iter()
            .map(value)
            .collect::<Result<_, _>>()?,
        inserted: source.inserted,
        touched: source.touched.into_iter().map(|flag| flag != 0).collect(),
    })
}

impl Default for ffi::JsonViewStateDto {
    fn default() -> Self {
        Self::Invalid
    }
}

impl From<JsonViewReadiness> for ffi::JsonViewStateDto {
    fn from(readiness: JsonViewReadiness) -> Self {
        match readiness {
            JsonViewReadiness::Ready => Self::Ready,
            JsonViewReadiness::NeedsDeferred => Self::NeedsDeferred,
            JsonViewReadiness::Invalid => Self::Invalid,
            JsonViewReadiness::Unavailable => Self::Unavailable,
        }
    }
}

fn output(
    result: Result<String, JsonViewError>,
    readiness: impl FnOnce() -> JsonViewReadiness,
    budget: usize,
    cell: bool,
) -> ffi::JsonViewResultDto {
    match result {
        Ok(json) => ffi::JsonViewResultDto {
            state: ffi::JsonViewStateDto::Ready,
            json,
            ..Default::default()
        },
        Err(error) => ffi::JsonViewResultDto {
            state: json_failure_readiness(&error, readiness()).into(),
            error: json_view_error_message(error, budget, cell),
            ..Default::default()
        },
    }
}

fn invalid_input(budget: usize, cell: bool) -> ffi::JsonViewResultDto {
    output(
        Err(JsonViewError::InvalidInput),
        || JsonViewReadiness::Invalid,
        budget,
        cell,
    )
}

fn budget(bytes: u64) -> usize {
    usize::try_from(bytes).unwrap_or(usize::MAX)
}

pub fn render_json_cell_policy(
    column_dto: ffi::ColumnDto,
    cell_dto: ffi::CellDto,
    resolved: Vec<ffi::CellDto>,
    budget_bytes: u64,
    valid_unicode: bool,
) -> ffi::JsonViewResultDto {
    let budget = budget(budget_bytes);
    let (true, Ok(original)) = (valid_unicode, value(cell_dto)) else {
        return invalid_input(budget, true);
    };
    let column = column(column_dto);
    let result = (|| {
        if resolved.len() > 1 {
            return Err(JsonViewError::InvalidInput);
        }
        let resolved = resolved.into_iter().next().map(value).transpose()?;
        render_json_cell(&column, &original, resolved.as_ref(), budget)
    })();
    output(
        result,
        || json_cell_readiness(&column, &original),
        budget,
        true,
    )
}

pub fn render_json_row_policy(
    columns: Vec<ffi::ColumnDto>,
    row_dto: ffi::JsonViewRowDto,
    resolved: Vec<ffi::JsonResolvedCellDto>,
    budget_bytes: u64,
    valid_unicode: bool,
) -> ffi::JsonViewResultDto {
    let budget = budget(budget_bytes);
    let (true, Ok(row)) = (valid_unicode, row(row_dto)) else {
        return invalid_input(budget, false);
    };
    let columns = columns.into_iter().map(column).collect::<Vec<_>>();
    let result = (|| {
        let mut values = BTreeMap::new();
        for entry in resolved {
            if entry.row != 0
                || values
                    .insert(entry.column as usize, value(entry.value)?)
                    .is_some()
            {
                return Err(JsonViewError::InvalidResolution);
            }
        }
        render_json_row(&columns, &row, &values, budget)
    })();
    output(
        result,
        || json_row_readiness(&columns, &row, budget),
        budget,
        false,
    )
}

pub fn render_json_page_policy(
    columns: Vec<ffi::ColumnDto>,
    rows: Vec<ffi::JsonViewRowDto>,
    resolved: Vec<ffi::JsonResolvedCellDto>,
    budget_bytes: u64,
    valid_unicode: bool,
) -> ffi::JsonViewResultDto {
    let budget = budget(budget_bytes);
    let rows = rows.into_iter().map(row).collect::<Result<Vec<_>, _>>();
    let (true, Ok(rows)) = (valid_unicode, rows) else {
        return invalid_input(budget, false);
    };
    let columns = columns.into_iter().map(column).collect::<Vec<_>>();
    let result = (|| {
        let mut values = BTreeMap::new();
        for entry in resolved {
            if values
                .insert(
                    (entry.row as usize, entry.column as usize),
                    value(entry.value)?,
                )
                .is_some()
            {
                return Err(JsonViewError::InvalidResolution);
            }
        }
        render_json_page(&columns, &rows, &values, budget)
    })();
    output(
        result,
        || json_page_readiness(&columns, &rows, budget),
        budget,
        false,
    )
}
