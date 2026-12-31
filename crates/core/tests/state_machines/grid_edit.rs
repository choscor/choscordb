use choscordb_core::grid_edit_machine::{
    EditPhase, GridEditEvent, GridEditState, TransactionPhase, change_count_text,
    pending_changes_text, present, step,
};
use choscordb_driver_api::{EDITS_NEED_NO_TRANSACTION, Tone};

fn state(edits: EditPhase, transaction: TransactionPhase) -> GridEditState {
    GridEditState { edits, transaction }
}

#[test]
fn step_matches_the_spec_transition_table() {
    crate::table::load("grid_edit").assert_step(&GridEditState::ALL, &GridEditEvent::ALL, step);
}

#[test]
fn presentation_matches_the_spec_table() {
    crate::table::load("grid_edit").assert_present(&GridEditState::ALL, |state| present(state, ""));
}

#[test]
fn an_open_transaction_blocks_apply_and_explains_why() {
    let pending = state(EditPhase::Pending, TransactionPhase::Active);
    assert!(step(&pending, &GridEditEvent::Apply).is_err());
    assert_eq!(present(&pending, "").message, EDITS_NEED_NO_TRANSACTION);
    let reviewing = state(EditPhase::Reviewing, TransactionPhase::Active);
    assert!(step(&reviewing, &GridEditEvent::Apply).is_err());
    assert_eq!(present(&reviewing, "").message, EDITS_NEED_NO_TRANSACTION);
}

#[test]
fn only_reviewed_changes_are_applied() {
    let apply = |edits| {
        step(
            &state(edits, TransactionPhase::Inactive),
            &GridEditEvent::Apply,
        )
    };
    for edits in EditPhase::ALL {
        let applying = state(EditPhase::Applying, TransactionPhase::Inactive);
        assert_eq!(
            apply(edits).ok(),
            (edits == EditPhase::Reviewing).then_some(applying)
        );
    }
}

#[test]
fn a_disconnect_during_apply_has_an_unknown_outcome_and_ends_the_transaction() {
    assert_eq!(
        step(
            &state(EditPhase::Applying, TransactionPhase::Inactive),
            &GridEditEvent::Disconnect
        ),
        Ok(state(EditPhase::Unknown, TransactionPhase::Inactive))
    );
    assert_eq!(
        step(
            &state(EditPhase::Pending, TransactionPhase::Active),
            &GridEditEvent::Disconnect
        ),
        Ok(state(EditPhase::Pending, TransactionPhase::Inactive))
    );
}

#[test]
fn a_failed_apply_ends_with_a_recovery_hint() {
    let failed = present(
        &state(EditPhase::Failed, TransactionPhase::Inactive),
        "duplicate key",
    );
    assert_eq!(failed.tone, Tone::Error);
    assert_eq!(
        failed.message,
        "Could not apply the grid changes: duplicate key. Correct the changes, then apply them again."
    );
    assert_eq!(failed.toast, None);
}

#[test]
fn an_unknown_outcome_does_not_tell_the_user_to_retry() {
    let unknown = present(
        &state(EditPhase::Unknown, TransactionPhase::Inactive),
        "The connection was lost.",
    );
    assert_eq!(unknown.tone, Tone::Error);
    assert_eq!(
        unknown.message,
        "Could not confirm that all grid changes are saved: The connection was lost. Refresh and check the data before you apply the changes again."
    );
}

#[test]
fn the_unsaved_changes_text_gives_the_total_and_only_the_kinds_that_exist() {
    assert_eq!(pending_changes_text(0, 0, 0), "No unsaved changes");
    assert_eq!(pending_changes_text(1, 0, 0), "1 change · 1 edited");
    assert_eq!(
        pending_changes_text(1, 0, 1),
        "2 changes · 1 edited, 1 deleted"
    );
    assert_eq!(
        pending_changes_text(1, 2, 3),
        "6 changes · 1 edited, 2 added, 3 deleted"
    );
    assert_eq!(change_count_text(0), "No changes yet");
    assert_eq!(change_count_text(1), "1 change");
    assert_eq!(change_count_text(4), "4 changes");
}
