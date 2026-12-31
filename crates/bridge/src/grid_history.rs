use crate::ffi;
use choscordb_core::{GridHistory, GridHistoryAction};

#[derive(Default)]
pub struct RustGridHistory {
    inner: GridHistory,
}

const NO_STEP: u64 = 0;

pub fn grid_history_new() -> Box<RustGridHistory> {
    Box::new(RustGridHistory {
        inner: GridHistory::default(),
    })
}

pub fn grid_history_record(
    history: &mut RustGridHistory,
    action: ffi::GridHistoryActionDto,
    bytes: u64,
) -> ffi::GridHistoryRecordDto {
    use ffi::GridHistoryActionDto as Dto;
    let action = match action {
        Dto::SetNull => GridHistoryAction::SetNull,
        Dto::Paste => GridHistoryAction::Paste,
        Dto::AddRow => GridHistoryAction::AddRow,
        Dto::DuplicateRow => GridHistoryAction::DuplicateRow,
        Dto::DeleteRows => GridHistoryAction::DeleteRows,
        Dto::RestoreRows => GridHistoryAction::RestoreRows,
        Dto::Discard => GridHistoryAction::Discard,
        Dto::ChangeStructure => GridHistoryAction::ChangeStructure,
        _ => GridHistoryAction::EditCell,
    };
    let recorded = history.inner.record(action, bytes);
    ffi::GridHistoryRecordDto {
        id: recorded.id.unwrap_or(NO_STEP),
        dropped: recorded.dropped,
    }
}

pub fn grid_history_undo(history: &mut RustGridHistory) -> u64 {
    history.inner.undo().unwrap_or(NO_STEP)
}

pub fn grid_history_redo(history: &mut RustGridHistory) -> u64 {
    history.inner.redo().unwrap_or(NO_STEP)
}

pub fn grid_history_labels(history: &RustGridHistory) -> ffi::GridHistoryLabelsDto {
    ffi::GridHistoryLabelsDto {
        undo: history.inner.undo_label().unwrap_or_default(),
        redo: history.inner.redo_label().unwrap_or_default(),
    }
}

pub fn grid_history_clear(history: &mut RustGridHistory) {
    history.inner.clear();
}
