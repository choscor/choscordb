use crate::text::{column, database_type, pick, rest, structured, value};
use arbitrary::{Result, Unstructured};
use choscordb_core::{
    FilterOperator, GridRect, parse_explain, parse_measured, pdf_page_image, plan_grid_paste,
    quick_filter, value_matches, value_preview as preview,
};
use choscordb_driver_api::{
    Column, GridEditDriver, MeasuredPlanFormat, Row, Value, foreign_key_predicate,
};
use choscordb_export::{
    ClipboardFormat, CsvOptions, ExportFormat, SqlDialect, encode_row, render_clipboard,
};
use choscordb_result_store::{
    CopyCell, CopyRequest, JsonViewRow, json_page_readiness, render_copy_tsv, render_json_cell,
    render_json_page,
};
use std::collections::BTreeMap;

const BUDGET: usize = 1024 * 1024;
const BINARY_OIDS: &[u32] = &[
    16, 17, 18, 19, 20, 21, 23, 25, 114, 142, 700, 701, 1042, 1043, 1082, 1083, 1114, 1184, 1266,
    1700, 2950, 3802,
];

pub(crate) fn postgres_value(data: &[u8]) -> std::io::Result<()> {
    let Some((&oid, bytes)) = data.split_first() else {
        return Ok(());
    };
    let oid = BINARY_OIDS
        .get(usize::from(oid) % BINARY_OIDS.len())
        .copied()
        .unwrap_or_default();
    drop(choscordb_postgres_values::decode_bounded(
        oid,
        Some(bytes),
        BUDGET,
    ));
    Ok(())
}

pub(crate) fn value_preview(data: &[u8]) -> std::io::Result<()> {
    let mut input = Unstructured::new(data);
    let Ok((binary, database_type)) =
        (|| -> Result<(bool, String)> { Ok((input.arbitrary()?, database_type(&mut input)?)) })()
    else {
        return Ok(());
    };
    let bytes = input.take_rest();
    if !bytes.starts_with(b"%PDF-") {
        preview(bytes, binary, &database_type);
    }
    Ok(())
}

pub(crate) fn pdf_preview(data: &[u8]) -> std::io::Result<()> {
    preview(data, true, "bytea");
    drop(pdf_page_image(data, 2));
    Ok(())
}

const DRIVERS: &[GridEditDriver] = &[
    GridEditDriver::Sqlite,
    GridEditDriver::Postgres,
    GridEditDriver::Mysql,
    GridEditDriver::Oracle,
    GridEditDriver::SqlServer,
    GridEditDriver::Duckdb,
    GridEditDriver::ClickHouse,
];

fn plan(input: &mut Unstructured<'_>) -> Result<()> {
    let driver = pick(input, DRIVERS)?;
    let rows: Vec<Row> = match driver {
        GridEditDriver::Postgres | GridEditDriver::Mysql => vec![vec![Value::Json(rest(input))]],
        GridEditDriver::Duckdb => vec![vec![Value::Null, Value::Text(rest(input))]],
        _ => {
            let width = input.int_in_range(1..=12)?;
            let rows = input.int_in_range(1..=8)?;
            (0..rows)
                .map(|_| (0..width).map(|_| value(input)).collect())
                .collect::<Result<_>>()?
        }
    };
    drop(parse_explain(driver, &rows));
    for format in [
        MeasuredPlanFormat::PostgresJson,
        MeasuredPlanFormat::MysqlTree,
        MeasuredPlanFormat::MariadbJson,
        MeasuredPlanFormat::DuckdbJson,
    ] {
        drop(parse_measured(format, &rows));
    }
    Ok(())
}

pub(crate) fn explain_plan(data: &[u8]) -> std::io::Result<()> {
    structured(data, plan)
}

const FILTERS: &[FilterOperator] = &[
    FilterOperator::Contains,
    FilterOperator::Like,
    FilterOperator::NotLike,
    FilterOperator::In,
    FilterOperator::Equals,
    FilterOperator::LessThan,
    FilterOperator::GreaterThanOrEqual,
];

fn export_and_copy(columns: &[Column], rows: &[Row]) {
    let sql = |dialect| ExportFormat::SqlInsert {
        table: vec!["t".into()],
        dialect,
    };
    for format in [
        ExportFormat::Csv(CsvOptions::default()),
        ExportFormat::Json,
        ExportFormat::JsonLines,
        ExportFormat::Xlsx,
        sql(SqlDialect::Postgres),
        sql(SqlDialect::Mysql),
    ] {
        for row in rows {
            drop(encode_row(&format, columns, row, false));
        }
    }
    let names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    for format in [ClipboardFormat::Markdown, ClipboardFormat::Html] {
        drop(render_clipboard(&format, &names, rows));
    }
    let copied = |original: &Value| {
        Some(CopyCell {
            original: original.clone(),
            resolved: None,
            inserted_omitted: false,
        })
    };
    drop(render_copy_tsv(CopyRequest {
        rows: rows
            .iter()
            .map(|row| row.iter().map(copied).collect())
            .collect(),
        resolutions: Vec::new(),
        byte_budget: BUDGET,
    }));
}

fn show_as_json(columns: &[Column], rows: &[Row]) {
    let views: Vec<JsonViewRow> = rows
        .iter()
        .map(|cells| JsonViewRow {
            cells: cells.clone(),
            inserted: false,
            touched: vec![false; cells.len()],
        })
        .collect();
    json_page_readiness(columns, &views, BUDGET);
    drop(render_json_page(columns, &views, &BTreeMap::new(), BUDGET));
}

fn filter(column: &Column, cell: &Value, other: Option<&Value>) {
    drop(render_json_cell(column, cell, None, BUDGET));
    drop(foreign_key_predicate(&column.name, cell));
    for option in quick_filter::options(&column.name, cell) {
        drop(quick_filter::predicate(&column.name, cell, option.operator));
    }
    for operator in FILTERS {
        drop(value_matches(cell, *operator, other));
    }
}

fn results(input: &mut Unstructured<'_>) -> Result<()> {
    let width = input.int_in_range(1..=4)?;
    let columns = (0..width)
        .map(|_| column(input))
        .collect::<Result<Vec<_>>>()?;
    let height = input.int_in_range(1..=3)?;
    let rows = (0..height)
        .map(|_| (0..width).map(|_| value(input)).collect())
        .collect::<Result<Vec<Row>>>()?;
    export_and_copy(&columns, &rows);
    show_as_json(&columns, &rows);
    for row in &rows {
        for (column, cell) in columns.iter().zip(row) {
            filter(column, cell, row.last());
        }
    }
    Ok(())
}

pub(crate) fn result_values(data: &[u8]) -> std::io::Result<()> {
    structured(data, results)
}

fn paste(input: &mut Unstructured<'_>) -> Result<()> {
    let [top, left, rows, columns]: [u8; 4] = input.arbitrary()?;
    let wide: bool = input.arbitrary()?;
    let end = if wide { u32::MAX } else { 64 };
    let selection = GridRect {
        top: u32::from(top),
        left: u32::from(left),
        rows: u32::from(rows),
        columns: u32::from(columns),
    };
    drop(plan_grid_paste(&rest(input), selection, end, end));
    Ok(())
}

pub(crate) fn grid_paste(data: &[u8]) -> std::io::Result<()> {
    structured(data, paste)
}
