use crate::ErrorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatusKind {
    None,
    Loading,
    Failed,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryAction {
    None,
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatusCause {
    Connecting,
    ChildrenLoading,
    ChildrenFailed,
    ConnectionFailed,
    ConnectionUnavailable,
    ConnectionDeselected,
    RevealFailed,
    ObjectUnavailable,
    Connected,
    Hidden,
    Disconnected,
    ChildrenCached,
    ChildrenCachedFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowStatus {
    pub kind: RowStatusKind,
    pub retry: RetryAction,
    pub message: String,
}

pub const PANEL_NOTICE_MILLISECONDS: u32 = 6_000;
pub const FILTER_DELAY_MILLISECONDS: u32 = 150;
pub const LAYOUT_SAVE_DELAY_MILLISECONDS: u32 = 300;
pub const TAB_COUNT_SAMPLE_MILLISECONDS: u32 = 1_000;
pub const RECOVERY_SAVE_DELAY_MILLISECONDS: u32 = 350;
pub const COMPLETION_DELAY_MILLISECONDS: u32 = 60;
pub const JSON_MENU_RETRY_MILLISECONDS: u32 = 20;
pub const TRUST_VALIDITY_POLL_MILLISECONDS: u32 = 50;
pub const SIGNAL_COALESCE_MILLISECONDS: u32 = 200;
pub const STARTUP_POLL_MILLISECONDS: u32 = 10;
pub const RUN_CLOCK_MILLISECONDS: u32 = 1_000;
pub const RECENT_HISTORY_ROWS: u32 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryHint {
    Retry,
    RetryQuery,
    RefineOrRetry,
    Refresh,
    ActivatePin,
    RetryFromNavigator,
    RetryFromHistory,
    OpenPreferences,
    RetryOrResetAppearance,
    RetryAppearanceBeforeSave,
    RestoreConnection,
    RefreshNavigator,
    CheckConnection,
    ReconnectAndRefresh,
    RetryRecovery,
    RetryConnection,
    InspectSshServer,
    UseApprovedKey,
    RetryApproval,
    ReconnectManually,
    ReconnectAndRefreshNavigator,
    CheckFile,
    CheckValue,
    CheckCredentials,
    CheckSsl,
    CheckNetwork,
    ChooseSupported,
    ReduceWork,
    CorrectQuery,
    CheckDataFirst,
    CheckProfile,
    CorrectChanges,
    CorrectImport,
    CorrectSqlFile,
    ReconnectThenRetry,
    ReportFault,
}

impl RecoveryHint {
    pub const ALL: [Self; 36] = [
        Self::Retry,
        Self::RetryQuery,
        Self::RefineOrRetry,
        Self::Refresh,
        Self::ActivatePin,
        Self::RetryFromNavigator,
        Self::RetryFromHistory,
        Self::OpenPreferences,
        Self::RetryOrResetAppearance,
        Self::RetryAppearanceBeforeSave,
        Self::RestoreConnection,
        Self::RefreshNavigator,
        Self::CheckConnection,
        Self::ReconnectAndRefresh,
        Self::RetryRecovery,
        Self::RetryConnection,
        Self::InspectSshServer,
        Self::UseApprovedKey,
        Self::RetryApproval,
        Self::ReconnectManually,
        Self::ReconnectAndRefreshNavigator,
        Self::CheckFile,
        Self::CheckValue,
        Self::CheckCredentials,
        Self::CheckSsl,
        Self::CheckNetwork,
        Self::ChooseSupported,
        Self::ReduceWork,
        Self::CorrectQuery,
        Self::CheckDataFirst,
        Self::CheckProfile,
        Self::CorrectChanges,
        Self::CorrectImport,
        Self::CorrectSqlFile,
        Self::ReconnectThenRetry,
        Self::ReportFault,
    ];
}

pub fn recovery_hint(hint: RecoveryHint) -> &'static str {
    match hint {
        RecoveryHint::Retry => "Retry.",
        RecoveryHint::RetryQuery => "Retry the query.",
        RecoveryHint::RefineOrRetry => "Refine the text or retry.",
        RecoveryHint::Refresh => "Refresh to retry.",
        RecoveryHint::ActivatePin => "Activate the pin to retry.",
        RecoveryHint::RetryFromNavigator => "Retry from the navigator.",
        RecoveryHint::RetryFromHistory => "Retry from Query history.",
        RecoveryHint::OpenPreferences => "Open Settings to retry.",
        RecoveryHint::RetryOrResetAppearance => "Retry or reset the appearance in Settings.",
        RecoveryHint::RetryAppearanceBeforeSave => {
            "Retry loading appearance or reset it before saving."
        }
        RecoveryHint::RestoreConnection => "Restore it in the sidebar, then retry.",
        RecoveryHint::RefreshNavigator => "Refresh the navigator and try again.",
        RecoveryHint::CheckConnection => "Check the connection and retry.",
        RecoveryHint::ReconnectAndRefresh => "Reconnect and refresh before retrying.",
        RecoveryHint::RetryRecovery => "Retry recovery or close without saving.",
        RecoveryHint::RetryConnection => "Retry the connection.",
        RecoveryHint::InspectSshServer => "Inspect the current SSH server before retrying.",
        RecoveryHint::UseApprovedKey => "Retry the connection to use it.",
        RecoveryHint::RetryApproval => "Check the selected file or retry approval.",
        RecoveryHint::ReconnectManually => "Reconnect manually.",
        RecoveryHint::ReconnectAndRefreshNavigator => "Reconnect and refresh the navigator.",
        RecoveryHint::CheckFile => "Check the file and its folder, then retry.",
        RecoveryHint::CheckValue => "Correct this, then try again.",
        RecoveryHint::CheckCredentials => "Check the user name and the password, then retry.",
        RecoveryHint::CheckSsl => "Check the SSL settings of the connection, then retry.",
        RecoveryHint::CheckNetwork => {
            "Check the network or set a longer timeout in Settings, then retry."
        }
        RecoveryHint::ChooseSupported => "Choose an option that this database supports.",
        RecoveryHint::ReduceWork => "Work with fewer rows or close a result, then retry.",
        RecoveryHint::CorrectQuery => "Correct the statement and run it again.",
        RecoveryHint::CheckDataFirst => {
            "Refresh and check the data before you apply the changes again."
        }
        RecoveryHint::CheckProfile => "Check the connection details, then try again.",
        RecoveryHint::CorrectChanges => "Correct the changes, then apply them again.",
        RecoveryHint::CorrectImport => "Correct the file or the settings, then import again.",
        RecoveryHint::CorrectSqlFile => "Correct the file, then run it again.",
        RecoveryHint::ReconnectThenRetry => "Reconnect, then try again.",
        RecoveryHint::ReportFault => "Retry, or export the diagnostics from Help.",
    }
}

pub fn failure_hint(kind: ErrorKind, action: RecoveryHint) -> RecoveryHint {
    match kind {
        ErrorKind::Authentication
        | ErrorKind::SshAuthentication
        | ErrorKind::ProxyAuthentication => RecoveryHint::CheckCredentials,
        ErrorKind::Tls => RecoveryHint::CheckSsl,
        ErrorKind::Timeout => RecoveryHint::CheckNetwork,
        ErrorKind::Connection => RecoveryHint::CheckConnection,
        ErrorKind::Disconnected => RecoveryHint::ReconnectThenRetry,
        ErrorKind::Unsupported => RecoveryHint::ChooseSupported,
        ErrorKind::StaleHandle => RecoveryHint::Refresh,
        ErrorKind::ResourceLimit => RecoveryHint::ReduceWork,
        ErrorKind::OutcomeUnknown | ErrorKind::Conflict => RecoveryHint::CheckDataFirst,
        ErrorKind::Internal => RecoveryHint::ReportFault,
        ErrorKind::Io => RecoveryHint::CheckFile,
        ErrorKind::InvalidInput if action == RecoveryHint::Retry => RecoveryHint::CheckValue,
        ErrorKind::InvalidInput | ErrorKind::Query | ErrorKind::Cancelled => action,
    }
}

pub fn row_status(cause: RowStatusCause, detail: &str) -> RowStatus {
    use RetryAction as Retry;
    use RowStatusCause as Cause;
    use RowStatusKind as Kind;
    let detail = detail.trim();
    let (kind, retry, message) = match cause {
        Cause::Connecting => (Kind::Loading, Retry::None, "Connecting…".to_owned()),
        Cause::ChildrenLoading => (Kind::Loading, Retry::None, "Loading children…".to_owned()),
        Cause::ChildrenFailed => (
            Kind::Failed,
            Retry::Refresh,
            could_not("Could not load children", detail),
        ),
        Cause::ChildrenCached => (
            Kind::Loading,
            Retry::None,
            "Showing saved children. Loading current children…".to_owned(),
        ),
        Cause::ChildrenCachedFailed => (
            Kind::Failed,
            Retry::Refresh,
            format!(
                "Showing saved children. {}",
                could_not("Could not load current children", detail)
            ),
        ),
        Cause::ConnectionFailed => failed("Connection failed."),
        Cause::ConnectionUnavailable => failed("Connection unavailable."),
        Cause::ConnectionDeselected => failed("Connection no longer selected."),
        Cause::RevealFailed if detail.is_empty() => return row_status(Cause::ChildrenFailed, ""),
        Cause::RevealFailed => failed(detail),
        Cause::ObjectUnavailable => (
            Kind::Unavailable,
            Retry::None,
            sentence(detail, "Unavailable").to_owned(),
        ),
        Cause::Connected => (Kind::None, Retry::None, "Connected".to_owned()),
        Cause::Hidden => (Kind::None, Retry::None, "Hidden".to_owned()),
        Cause::Disconnected => (Kind::None, Retry::None, "Disconnected".to_owned()),
    };
    RowStatus {
        kind,
        retry,
        message,
    }
}

fn could_not(failure: &str, detail: &str) -> String {
    crate::failure_message(failure, detail, RecoveryHint::Refresh)
}

fn failed(reason: &str) -> (RowStatusKind, RetryAction, String) {
    (
        RowStatusKind::Failed,
        RetryAction::Refresh,
        format!("{reason} {}", recovery_hint(RecoveryHint::Refresh)),
    )
}

fn sentence<'a>(detail: &'a str, fallback: &'a str) -> &'a str {
    if detail.is_empty() { fallback } else { detail }
}
