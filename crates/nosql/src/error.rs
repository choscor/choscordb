use choscordb_driver_api::{DriverError, ErrorKind};

pub fn invalid(message: impl Into<String>) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

pub fn unsupported(message: impl Into<String>) -> DriverError {
    DriverError::new(ErrorKind::Unsupported, message)
}

pub fn lost(label: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        format!("The connection to {label} ended. Connect again."),
    )
}

pub fn unreadable(label: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        format!("{label} returned data that ChoscorDB cannot read."),
    )
}

pub fn stale(dataset: &str) -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        format!("{dataset} no longer exists. Refresh the list."),
    )
}

pub(crate) fn closed(label: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        format!("The {label} connection is closed."),
    )
}

pub(crate) fn cancelled() -> DriverError {
    DriverError::new(ErrorKind::Cancelled, "The query was cancelled.")
}

pub(crate) fn timed_out() -> DriverError {
    DriverError::new(ErrorKind::Timeout, "The query timed out.")
}

pub(crate) fn no_transactions(label: &str) -> DriverError {
    unsupported(format!(
        "ChoscorDB does not use transactions for {label}. Each statement takes effect immediately."
    ))
}

pub(crate) fn schema_limit() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "The result columns exceed the memory budget.",
    )
}

pub(crate) fn over_budget() -> DriverError {
    DriverError::new(ErrorKind::ResourceLimit, "Result exceeds the memory budget")
}

pub(crate) fn worker_failed(label: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        format!("The {label} worker stopped unexpectedly."),
    )
}

pub(crate) fn fields_changed() -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        "A new field appeared while the data was open. Refresh the data to see it.",
    )
}
