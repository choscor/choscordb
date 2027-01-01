use choscordb_driver_api::{RetryAction, RowStatusCause, RowStatusKind, row_status};

#[test]
fn loading_rows_show_progress_without_a_retry() {
    for cause in [RowStatusCause::Connecting, RowStatusCause::ChildrenLoading] {
        let status = row_status(cause, "");
        assert_eq!(status.kind, RowStatusKind::Loading);
        assert_eq!(status.retry, RetryAction::None);
        assert!(!status.message.is_empty());
    }
}

#[test]
fn failed_rows_name_the_one_refresh_gesture() {
    let failed = row_status(RowStatusCause::ChildrenFailed, "permission denied");
    assert_eq!(failed.kind, RowStatusKind::Failed);
    assert_eq!(failed.retry, RetryAction::Refresh);
    assert_eq!(
        failed.message,
        "Could not load children: permission denied. Refresh to retry."
    );
    assert_eq!(
        row_status(RowStatusCause::ChildrenFailed, "").message,
        "Could not load children. Refresh to retry."
    );
    assert_eq!(
        row_status(
            RowStatusCause::RevealFailed,
            "The object could not be shown."
        )
        .message,
        "The object could not be shown. Refresh to retry."
    );
    for cause in [
        RowStatusCause::ConnectionFailed,
        RowStatusCause::ConnectionUnavailable,
        RowStatusCause::ConnectionDeselected,
    ] {
        let status = row_status(cause, "");
        assert_eq!(status.kind, RowStatusKind::Failed);
        assert_eq!(status.retry, RetryAction::Refresh);
        assert!(status.message.ends_with(" Refresh to retry."), "{cause:?}");
    }
}

#[test]
fn connection_states_without_a_problem_have_no_icon() {
    for (cause, message) in [
        (RowStatusCause::Connected, "Connected"),
        (RowStatusCause::Hidden, "Hidden"),
        (RowStatusCause::Disconnected, "Disconnected"),
    ] {
        let status = row_status(cause, "");
        assert_eq!(status.kind, RowStatusKind::None);
        assert_eq!(status.retry, RetryAction::None);
        assert_eq!(status.message, message);
    }
    let missing = row_status(RowStatusCause::ObjectUnavailable, "");
    assert_eq!(missing.kind, RowStatusKind::Unavailable);
    assert_eq!(missing.retry, RetryAction::None);
    assert_eq!(missing.message, "Unavailable");
    let moved = row_status(
        RowStatusCause::ObjectUnavailable,
        "The pinned object is no longer in its saved location.",
    );
    assert_eq!(moved.kind, RowStatusKind::Unavailable);
    assert_eq!(
        moved.message,
        "The pinned object is no longer in its saved location."
    );
}

#[test]
fn recovery_hints_are_one_sentence_and_rows_use_them() {
    use choscordb_driver_api::{RecoveryHint, recovery_hint};
    assert_eq!(recovery_hint(RecoveryHint::Retry), "Retry.");
    assert_eq!(
        recovery_hint(RecoveryHint::RefineOrRetry),
        "Refine the text or retry."
    );
    assert_eq!(
        recovery_hint(RecoveryHint::OpenPreferences),
        "Open Settings to retry."
    );
    for hint in RecoveryHint::ALL {
        let text = recovery_hint(hint);
        assert!(text.ends_with('.'), "{hint:?}: {text}");
        assert_eq!(text.matches(". ").count(), 0, "{hint:?}: {text}");
    }
    let failed = row_status(RowStatusCause::ConnectionFailed, "");
    assert!(
        failed
            .message
            .ends_with(recovery_hint(RecoveryHint::Refresh))
    );
}

#[test]
fn saved_children_never_show_as_current() {
    let loading = row_status(RowStatusCause::ChildrenCached, "");
    assert_eq!(loading.kind, RowStatusKind::Loading);
    assert_eq!(loading.retry, RetryAction::None);
    assert_eq!(
        loading.message,
        "Showing saved children. Loading current children…"
    );
    let failed = row_status(RowStatusCause::ChildrenCachedFailed, "timeout.");
    assert_eq!(failed.kind, RowStatusKind::Failed);
    assert_eq!(failed.retry, RetryAction::Refresh);
    assert_eq!(
        failed.message,
        "Showing saved children. Could not load current children: timeout. Refresh to retry."
    );
    assert_eq!(
        row_status(RowStatusCause::ChildrenCachedFailed, "").message,
        "Showing saved children. Could not load current children. Refresh to retry."
    );
}

#[test]
fn each_kind_of_error_says_what_failed_and_what_to_do_next() {
    use choscordb_driver_api::{
        ErrorKind, RecoveryHint, failure_hint, failure_message, recovery_hint,
    };
    let next_step = |kind| recovery_hint(failure_hint(kind, RecoveryHint::Retry));
    for kind in ErrorKind::ALL {
        assert_eq!(ErrorKind::from_name(&format!("{kind:?}")), Some(kind));
        let hint = failure_hint(kind, RecoveryHint::Retry);
        for detail in ["", "server said no", "server said no."] {
            let message = failure_message("Could not connect to Shop", detail, hint);
            assert!(message.starts_with("Could not connect to Shop"));
            assert!(message.ends_with(next_step(kind)), "{kind:?}: {message}");
            assert!(!message.contains(".."), "{kind:?}: {message}");
        }
    }
    assert_eq!(
        next_step(ErrorKind::Authentication),
        "Check the user name and the password, then retry."
    );
    assert_eq!(
        next_step(ErrorKind::Tls),
        "Check the SSL settings of the connection, then retry."
    );
    assert_eq!(
        next_step(ErrorKind::Timeout),
        "Check the network or set a longer timeout in Settings, then retry."
    );
    assert_eq!(ErrorKind::from_name("Unknown"), None);
}

#[test]
fn a_reason_that_gives_the_next_step_gets_no_second_one() {
    use choscordb_driver_api::{RecoveryHint, failure_message};
    assert_eq!(
        failure_message(
            "Could not connect",
            "The server refused. Check the server and the network.",
            RecoveryHint::CheckConnection
        ),
        "Could not connect: The server refused. Check the server and the network."
    );
    assert_eq!(
        failure_message(
            "Could not connect",
            "The server refused. Check that it runs there.",
            RecoveryHint::CheckConnection
        ),
        "Could not connect: The server refused. Check that it runs there."
    );
    assert_eq!(
        failure_message(
            "Could not apply the changes",
            "ERROR. Check constraint 'price' is violated.",
            RecoveryHint::CheckValue
        ),
        "Could not apply the changes: ERROR. Check constraint 'price' is violated. \
         Correct this, then try again."
    );
}

#[test]
fn a_failure_message_gives_its_hint_one_time() {
    use choscordb_driver_api::{RecoveryHint, failure_message};
    let once = failure_message("The file is not valid", "", RecoveryHint::Retry);
    assert_eq!(once, "The file is not valid. Retry.");
    assert_eq!(
        failure_message("The restore failed", &once, RecoveryHint::Retry),
        "The restore failed: The file is not valid. Retry."
    );
}

#[test]
fn a_note_stays_before_the_next_step() {
    use choscordb_driver_api::message_with_note;
    assert_eq!(
        message_with_note(
            "pg_dump is not in /tools. Choose the folder that contains it.",
            "No backup file was written."
        ),
        "pg_dump is not in /tools. No backup file was written. Choose the folder that contains it."
    );
    assert_eq!(
        message_with_note("The disk is full.", "No backup file was written."),
        "The disk is full. No backup file was written."
    );
}
