use choscordb_core::recovery_machine::{
    RecoveryEffect, RecoveryEvent, RecoveryPhase, RecoveryState, step,
};
use std::collections::BTreeSet;

fn state(phase: RecoveryPhase, closing: bool, file_busy: bool) -> RecoveryState {
    RecoveryState {
        phase,
        closing,
        file_busy,
    }
}

#[test]
fn step_matches_the_spec_transition_table() {
    crate::table::load("recovery").assert_step(
        &RecoveryState::all(),
        &RecoveryEvent::ALL,
        |s, e| step(s, e).map(|(next, _)| next),
    );
}

#[test]
fn effects_match_the_spec_table() {
    let actual: BTreeSet<_> = RecoveryState::all()
        .iter()
        .flat_map(|from| RecoveryEvent::ALL.map(|event| (*from, event)))
        .filter_map(|(from, event)| {
            let (_, effect) = step(&from, &event).ok()?;
            Some(
                serde_json::json!([
                    format!("{from:?}"),
                    format!("{event:?}"),
                    format!("{effect:?}")
                ])
                .to_string(),
            )
        })
        .collect();
    assert_eq!(actual, crate::table::load("recovery").rows("effects"));
}

#[test]
fn a_cancelled_close_after_a_failed_save_saves_again() {
    assert_eq!(
        step(
            &state(RecoveryPhase::SaveFailed, true, false),
            &RecoveryEvent::CancelClose
        ),
        Ok((
            state(RecoveryPhase::Dirty, false, false),
            RecoveryEffect::ScheduleSave
        ))
    );
}

#[test]
fn a_cancelled_close_after_a_failed_restore_reports_the_failure_again() {
    assert_eq!(
        step(
            &state(RecoveryPhase::RestoreFailed, true, false),
            &RecoveryEvent::CancelClose
        ),
        Ok((
            state(RecoveryPhase::RestoreFailed, false, false),
            RecoveryEffect::ReportUnrestored
        ))
    );
}

#[test]
fn a_close_waits_for_a_file_that_is_still_written() {
    let (waiting, effect) = step(
        &state(RecoveryPhase::Saving, true, true),
        &RecoveryEvent::Saved,
    )
    .unwrap();
    assert_eq!(effect, RecoveryEffect::None);
    assert!(!waiting.can_close());
    let written = RecoveryState {
        file_busy: false,
        ..waiting
    };
    assert_eq!(
        step(&written, &RecoveryEvent::FileFinished),
        Ok((written, RecoveryEffect::Close))
    );
    assert!(written.can_close());
}
