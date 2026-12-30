use choscordb_bridge::*;
use ffi::{CellDto, CellKindDto, ColumnDto, JsonViewRowDto, JsonViewStateDto};

const BUDGET: u64 = 4096;

fn column(database_type: &str) -> ColumnDto {
    ColumnDto {
        name: "value".into(),
        database_type: database_type.into(),
        ..Default::default()
    }
}

fn cell(kind: CellKindDto, text: &str) -> CellDto {
    CellDto {
        kind,
        text: text.into(),
        ..Default::default()
    }
}

fn row(cells: Vec<CellDto>) -> JsonViewRowDto {
    JsonViewRowDto {
        touched: vec![0; cells.len()],
        cells,
        inserted: false,
    }
}

#[test]
fn a_fault_shows_as_an_invalid_view() {
    assert!(ffi::JsonViewResultDto::default().state == JsonViewStateDto::Invalid);
}

#[test]
fn a_cell_view_reports_its_state_and_message() {
    let view = |database_type, source, valid| {
        render_json_cell_policy(column(database_type), source, vec![], BUDGET, valid)
    };
    let ready = view("json", cell(CellKindDto::Text, "[1]"), true);
    assert!(ready.state == JsonViewStateDto::Ready);
    assert_eq!(
        (ready.json.as_str(), ready.error.as_str()),
        ("[\n  1\n]", "")
    );

    let broken = view("json", cell(CellKindDto::Text, "{"), true);
    assert!(broken.state == JsonViewStateDto::Invalid);
    assert_eq!(broken.json, "");

    let plain = view("text", cell(CellKindDto::Text, "{"), true);
    assert!(plain.state == JsonViewStateDto::Unavailable);

    let unloaded = view("json", cell(CellKindDto::Deferred, ""), true);
    assert!(unloaded.state == JsonViewStateDto::NeedsDeferred);
    assert_eq!(
        unloaded.error,
        "Load every deferred value before viewing this row as JSON."
    );

    let unicode = view("json", cell(CellKindDto::Text, "[1]"), false);
    assert!(unicode.state == JsonViewStateDto::Invalid);
    assert_eq!(unicode.error, "This cell contains invalid JSON view input.");
}

#[test]
fn a_row_view_and_a_page_view_name_the_first_unavailable_value() {
    let unavailable = |database_type: &str, reason: &str| CellDto {
        kind: CellKindDto::Unavailable,
        database_type: database_type.into(),
        text: reason.into(),
        ..Default::default()
    };
    let source = || {
        row(vec![
            cell(CellKindDto::Integer, ""),
            unavailable("odd", "first"),
            unavailable("late", "second"),
        ])
    };
    let columns = || vec![column("integer"), column("odd"), column("late")];
    let shown = render_json_row_policy(columns(), source(), vec![], BUDGET, true);
    assert!(shown.state == JsonViewStateDto::Invalid);
    assert_eq!(
        shown.error,
        "This row contains an unavailable odd value: first"
    );
    let page = render_json_page_policy(columns(), vec![source()], vec![], BUDGET, true);
    assert!(page.state == JsonViewStateDto::Invalid);
    assert_eq!(page.error, shown.error);
}

#[test]
fn a_loaded_value_outside_the_row_is_refused() {
    let resolved = |row, column| {
        vec![ffi::JsonResolvedCellDto {
            row,
            column,
            value: cell(CellKindDto::Text, "{}"),
        }]
    };
    for resolved in [resolved(0, u32::MAX), resolved(u32::MAX, 0)] {
        let shown = render_json_row_policy(
            vec![column("json")],
            row(vec![cell(CellKindDto::Text, "{}")]),
            resolved,
            BUDGET,
            true,
        );
        assert!(shown.state == JsonViewStateDto::Invalid);
        assert_eq!(shown.error, "A loaded row value is invalid.");
    }
}
