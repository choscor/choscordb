use choscordb_core::{export_machine, pin_machine, profile_test_machine, updater_machine};
use choscordb_driver_api::{Body, Tone};

#[test]
fn export_step_and_presentation_match_the_spec() {
    use export_machine::{ExportEvent, ExportState, present, step};
    let table = crate::table::load("export");
    table.assert_step(&ExportState::ALL, &ExportEvent::ALL, step);
    table.assert_present(&ExportState::ALL, |state| present(state, ""));
    assert_eq!(
        present(&ExportState::Failed, "disk full").message,
        "Export failed: disk full. Retry."
    );
}

#[test]
fn an_export_that_finishes_while_it_cancels_succeeds() {
    use export_machine::{ExportEvent, ExportState, step};
    assert_eq!(
        step(&ExportState::Cancelling, &ExportEvent::Finish),
        Ok(ExportState::Succeeded)
    );
}

#[test]
fn updater_step_and_presentation_match_the_spec() {
    use updater_machine::{UpdaterEvent, UpdaterState, present, step};
    let table = crate::table::load("updater");
    table.assert_step(&UpdaterState::ALL, &UpdaterEvent::ALL, step);
    table.assert_present(&UpdaterState::ALL, |state| present(state, ""));
}

#[test]
fn a_staged_update_stays_ready_after_another_check() {
    use updater_machine::{UpdaterEvent as E, UpdaterState as S, step};
    assert_eq!(step(&S::ReadyToInstall, &E::Check), Ok(S::Checking));
    for state in [
        S::Checking,
        S::UpToDate,
        S::Available,
        S::Failed,
        S::Cancelled,
    ] {
        assert_eq!(step(&state, &E::Staged), Ok(S::ReadyToInstall), "{state:?}");
    }
    assert!(step(&S::Downloading, &E::Staged).is_err());
}

#[test]
fn a_failed_update_check_shows_a_toast_and_a_placeholder() {
    use updater_machine::{UpdaterState, present};
    let failed = present(&UpdaterState::Failed, "feed signature is invalid");
    assert_eq!(failed.body, Body::FailedPlaceholder);
    assert_eq!(
        failed.message,
        "Update failed: feed signature is invalid. Retry."
    );
    let toast = failed.toast.unwrap();
    assert_eq!(toast.text, failed.message);
    assert_eq!(toast.title, "Update failed");
}

#[test]
fn success_toasts_name_their_result() {
    use profile_test_machine::{ProfileOperation, ProfileTestState, present, present_operation};
    let title = |shown: choscordb_driver_api::Presentation| shown.toast.unwrap().title;
    assert_eq!(
        title(present(&ProfileTestState::Succeeded, "")),
        "Connection test succeeded"
    );
    assert_eq!(
        title(present_operation(ProfileOperation::Saved, "")),
        "Connection saved"
    );
    assert_eq!(
        title(present_operation(ProfileOperation::Deleted, "")),
        "Connection deleted"
    );
    let copy = present_operation(ProfileOperation::Duplicated, "");
    assert_eq!(copy.message, "Save this copy to keep it.");
    assert!(copy.toast.is_none());
    assert_eq!(
        title(present_operation(ProfileOperation::Connected, "")),
        "Connected"
    );
    assert_eq!(
        title(present_operation(
            ProfileOperation::Saved,
            "The keychain is locked."
        )),
        "Connection saved"
    );
}

#[test]
fn pin_step_and_presentation_match_the_spec() {
    use pin_machine::{PinEvent, PinState, present, step};
    let table = crate::table::load("pin");
    table.assert_step(&PinState::ALL, &PinEvent::ALL, step);
    table.assert_present(&PinState::ALL, |state| present(state, ""));
    assert_eq!(
        present(&PinState::Failed, "The connection failed.").message,
        format!(
            "The connection failed. {}",
            choscordb_driver_api::recovery_hint(choscordb_driver_api::RecoveryHint::ActivatePin)
        )
    );
}

#[test]
fn a_toast_body_does_not_repeat_its_title() {
    use profile_test_machine::{ProfileOperation, ProfileTestState, present, present_operation};
    let body = |shown: choscordb_driver_api::Presentation| shown.toast.unwrap().text;
    assert_eq!(body(present(&ProfileTestState::Succeeded, "")), "");
    assert_eq!(body(present_operation(ProfileOperation::Connected, "")), "");
    assert_eq!(
        body(present_operation(
            ProfileOperation::Saved,
            "The keychain is locked."
        )),
        "The keychain is locked."
    );
}

#[test]
fn profile_test_step_and_presentation_match_the_spec() {
    use profile_test_machine::{ProfileTestEvent, ProfileTestState, present, step};
    let table = crate::table::load("profile_test");
    table.assert_step(&ProfileTestState::ALL, &ProfileTestEvent::ALL, step);
    table.assert_present(&ProfileTestState::ALL, |state| present(state, ""));
}

#[test]
fn a_running_connection_test_is_neutral() {
    use profile_test_machine::{ProfileTestState, present};
    let testing = present(&ProfileTestState::Testing, "");
    assert!(testing.busy);
    assert_eq!(testing.tone, Tone::Neutral);
    assert_eq!(
        present(&ProfileTestState::Trusted, "").message,
        "SSH host key approved. Retry the connection to use it."
    );
}

#[test]
fn ssh_trust_and_grid_edit_notes_are_engine_owned() {
    use choscordb_core::grid_edit_machine::{GridEditNote, note};
    use choscordb_driver_api::{RecoveryHint, recovery_hint};
    use profile_test_machine::{SshTrustNote, ssh_trust_note};
    assert_eq!(
        ssh_trust_note(SshTrustNote::ApprovalStale),
        format!(
            "The approval request finished for the previous connection values. {}",
            recovery_hint(RecoveryHint::InspectSshServer)
        )
    );
    assert_eq!(
        ssh_trust_note(SshTrustNote::NoHostKeys),
        "No SSH host keys were returned."
    );
    assert_eq!(
        note(GridEditNote::PlanUnfinished),
        "The change check did not finish."
    );
    assert_eq!(note(GridEditNote::ReadOnly), "This result is read only.");
    assert_eq!(
        updater_machine::present(&updater_machine::UpdaterState::ReadyToInstall, "").message,
        "The update is downloaded. Choose Install Downloaded Update from the Updates menu when \
         you are ready."
    );
}

#[test]
fn profile_form_step_matches_the_spec() {
    use choscordb_core::profile_form_machine::{ProfileFormEvent, ProfileFormState, step};
    crate::table::load("profile_form").assert_step(
        &ProfileFormState::ALL,
        &ProfileFormEvent::ALL,
        step,
    );
}

#[test]
fn password_save_step_matches_the_spec() {
    use choscordb_core::password_save_machine::{PasswordSaveEvent, PasswordSaveState, step};
    crate::table::load("password_save").assert_step(
        &PasswordSaveState::ALL,
        &PasswordSaveEvent::ALL,
        step,
    );
}

#[test]
fn database_switch_step_matches_the_spec() {
    use choscordb_core::database_switch_machine::{DatabaseSwitchEvent, DatabaseSwitchState, step};
    crate::table::load("database_switch").assert_step(
        &DatabaseSwitchState::ALL,
        &DatabaseSwitchEvent::ALL,
        step,
    );
}

#[test]
fn shutdown_step_matches_the_spec() {
    use choscordb_core::shutdown_machine::{ShutdownEvent, ShutdownState, step};
    crate::table::load("shutdown").assert_step(&ShutdownState::ALL, &ShutdownEvent::ALL, step);
}
