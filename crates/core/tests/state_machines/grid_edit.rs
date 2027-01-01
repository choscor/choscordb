use choscordb_core::grid_edit_machine::{
    AppliedChanges, EditPhase, GridEditEvent, GridEditState, TransactionPhase, applied_report,
    change_count_text, pending_changes_text, present, step, undo_rule,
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

#[test]
fn the_report_says_if_changes_were_applied_or_undone_and_why_undo_is_missing() {
    let applied = applied_report(false, &[1, 1], "");
    assert_eq!(applied.title, "Changes applied");
    assert_eq!(applied.text, "Applied 2 changes (2 rows affected).");
    let undone = applied_report(true, &[1], "");
    assert_eq!(undone.title, "Changes undone");
    assert_eq!(undone.text, "Undid 1 change (1 row affected).");
    assert_eq!(
        applied_report(false, &[1], "The key is unknown.").text,
        "Applied 1 change (1 row affected). Undo is not available. The key is unknown."
    );
}

fn every_applied_changes() -> impl Iterator<Item = AppliedChanges> {
    (0u8..32).map(|bits| AppliedChanges {
        shown: bits & 1 != 0,
        connected: bits & 2 != 0,
        busy: bits & 4 != 0,
        staged: bits & 8 != 0,
        transaction_active: bits & 16 != 0,
    })
}

#[test]
fn an_undo_names_the_first_thing_that_blocks_it() {
    for applied in every_applied_changes() {
        let expected = if !applied.connected || applied.busy {
            Some("Finish the active work, then undo the applied changes.")
        } else if applied.staged {
            Some("Apply or discard the staged changes, then undo.")
        } else if applied.transaction_active {
            Some(EDITS_NEED_NO_TRANSACTION)
        } else {
            None
        };
        assert_eq!(undo_rule(applied).refusal, expected, "{applied:?}");
    }
}

#[test]
fn an_undo_is_offered_only_for_the_shown_live_connection_without_staged_changes() {
    for applied in every_applied_changes() {
        let expected = applied.shown && applied.connected && !applied.staged;
        assert_eq!(undo_rule(applied).offered, expected, "{applied:?}");
    }
}

#[test]
fn an_undo_starts_with_a_review_and_a_declined_undo_leaves_nothing_pending() {
    let idle = |edits| state(edits, TransactionPhase::Inactive);
    let undo = |edits| step(&idle(edits), &GridEditEvent::Undo).ok();
    for edits in [EditPhase::Clean, EditPhase::Pending, EditPhase::Failed] {
        assert_eq!(undo(edits), Some(idle(EditPhase::Reviewing)));
    }
    assert_eq!(undo(EditPhase::Applying), None);
    assert_eq!(undo(EditPhase::Unknown), None);
    assert_eq!(
        step(&idle(EditPhase::Reviewing), &GridEditEvent::Discard),
        Ok(idle(EditPhase::Clean))
    );
    let open = state(EditPhase::Clean, TransactionPhase::Active);
    assert!(step(&open, &GridEditEvent::Undo).is_err());
}
