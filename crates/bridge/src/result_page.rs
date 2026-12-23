use crate::ffi::{BridgeEvent, ResultFilterDraftDto, ResultFilterDto};
use choscordb_core::sql_filter_draft;

pub fn page_shape_error(event: &BridgeEvent, columns: u64) -> String {
    if event.row_count != 0 && u64::from(event.column_count) != columns {
        "Result page has an invalid column count.".into()
    } else if u64::from(event.row_count) * u64::from(event.column_count) != event.cells.len() as u64
    {
        "Result page has an invalid cell count.".into()
    } else {
        String::new()
    }
}

pub fn result_filter_draft(expression: &str) -> ResultFilterDraftDto {
    match sql_filter_draft(expression) {
        Ok(_) => ResultFilterDraftDto {
            valid: true,
            condition: ResultFilterDto {
                column: 0,
                operation: "sql".into(),
                value_kind: "text".into(),
                value: expression.into(),
            },
            error: String::new(),
        },
        Err(error) => ResultFilterDraftDto {
            error: error.into(),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_must_have_the_shape_of_its_result() {
        let mut event = BridgeEvent {
            row_count: 1,
            column_count: 2,
            cells: vec![Default::default(), Default::default()],
            ..Default::default()
        };
        assert_eq!(page_shape_error(&event, 2), "");
        assert!(page_shape_error(&event, 3).contains("column count"));
        event.cells.pop();
        assert!(page_shape_error(&event, 2).contains("cell count"));
        let empty = BridgeEvent::default();
        assert_eq!(page_shape_error(&empty, 3), "");
    }

    #[test]
    fn a_blank_filter_is_refused_and_other_text_stays_as_typed() {
        assert!(!result_filter_draft(" \t").valid);
        let draft = result_filter_draft(" id > 1 ");
        assert!(draft.valid && draft.error.is_empty());
        assert_eq!(draft.condition.value, " id > 1 ");
        assert_eq!(draft.condition.operation, "sql");
    }
}
