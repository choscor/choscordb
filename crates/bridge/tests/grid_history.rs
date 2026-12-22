use choscordb_bridge::{
    failure_text,
    ffi::{GridHistoryActionDto, RecoveryHintDto},
    grid_history_clear, grid_history_labels, grid_history_new, grid_history_record,
    grid_history_redo, grid_history_undo,
};

#[test]
fn history_ids_and_labels_cross_the_bridge() {
    let mut history = grid_history_new();
    assert_eq!(grid_history_undo(&mut history), 0);
    let paste = grid_history_record(&mut history, GridHistoryActionDto::Paste, 8);
    assert!(paste.id != 0 && paste.dropped.is_empty());
    assert_eq!(grid_history_labels(&history).undo, "Undo paste");
    assert_eq!(grid_history_undo(&mut history), paste.id);
    assert_eq!(grid_history_labels(&history).redo, "Redo paste");
    assert_eq!(grid_history_redo(&mut history), paste.id);
    let refused = grid_history_record(&mut history, GridHistoryActionDto::Discard, u64::MAX);
    assert_eq!((refused.id, refused.dropped), (0, vec![paste.id]));
    grid_history_record(&mut history, GridHistoryActionDto::AddRow, 8);
    grid_history_clear(&mut history);
    assert_eq!(grid_history_labels(&history).undo, "");
}

#[test]
fn a_failure_says_what_went_wrong_and_what_to_do() {
    assert_eq!(
        failure_text(
            "Could not save the file",
            "Disk is full.",
            RecoveryHintDto::CheckFile
        ),
        "Could not save the file: Disk is full. Check the file and its folder, then retry."
    );
}
