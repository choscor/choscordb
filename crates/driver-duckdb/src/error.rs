use choscordb_driver_api::{DriverError, ErrorKind};

const LOCK_SIGNS: [&str; 3] = [
    "Could not set lock on file",
    "Conflicting lock is held",
    "being used by another process",
];
pub(crate) const OPEN_WITH_OTHER_SETTINGS: &str = "This DuckDB file is already open in ChoscorDB with a different read-only setting. Disconnect the other connection, then connect again.";
const SETTINGS_SIGN: &str = "different configuration than existing connections";

fn category(message: &str) -> Option<&str> {
    let (category, _) = message.split_once(" Error: ")?;
    (category.len() < 40 && !category.contains(['\n', ':'])).then_some(category)
}

fn holder(message: &str) -> Option<&str> {
    let (_, rest) = message.split_once("lock is held in ")?;
    let (holder, _) = rest.split_once(')')?;
    let (program, process) = holder.rsplit_once(" (PID ")?;
    let numeric = !process.is_empty() && process.bytes().all(|byte| byte.is_ascii_digit());
    (numeric && !program.is_empty()).then(|| &rest[..holder.len() + 1])
}

pub(crate) fn from_engine(message: String) -> DriverError {
    if LOCK_SIGNS.iter().any(|sign| message.contains(sign)) {
        let program = holder(&message).map_or_else(
            || "Another program".to_owned(),
            |holder| format!("Another program, {holder},"),
        );
        return DriverError::new(
            ErrorKind::Connection,
            format!(
                "{program} has this DuckDB file open. DuckDB lets only one program write to a file. Close the file in that program, then connect again."
            ),
        )
        .with_code("IO");
    }
    if message.contains(SETTINGS_SIGN) {
        return DriverError::new(ErrorKind::Connection, OPEN_WITH_OTHER_SETTINGS)
            .with_code("Connection");
    }
    let category = category(&message).map(str::to_owned);
    let kind = match category.as_deref() {
        Some("INTERRUPT") => ErrorKind::Cancelled,
        Some("Out of Memory") => ErrorKind::ResourceLimit,
        Some("FATAL") => ErrorKind::Disconnected,
        Some("IO") => ErrorKind::Io,
        Some("Connection") => ErrorKind::Connection,
        Some("Invalid Input") => ErrorKind::InvalidInput,
        Some("INTERNAL") => ErrorKind::Internal,
        _ => ErrorKind::Query,
    };
    let error = DriverError::new(kind, message);
    match category {
        Some(category) => error.with_code(category),
        None => error,
    }
}

pub(crate) fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

pub(crate) fn cancelled() -> DriverError {
    DriverError::new(ErrorKind::Cancelled, "DuckDB query cancelled")
}

pub(crate) fn timed_out() -> DriverError {
    DriverError::new(ErrorKind::Timeout, "DuckDB query timed out")
}

pub(crate) fn closed() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "The DuckDB connection is closed")
}

pub(crate) fn stopped() -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        "The DuckDB worker stopped unexpectedly",
    )
}

pub(crate) fn stale(object: &str) -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        format!("The {object} no longer exists. Refresh the navigator."),
    )
}

pub(crate) fn over_budget() -> DriverError {
    DriverError::new(ErrorKind::ResourceLimit, "Result exceeds the memory budget")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_file_names_the_program_that_holds_it() {
        let error = from_engine("IO Error: Could not set lock on file \"/data/a.duckdb\": Conflicting lock is held in /usr/bin/python3.12 (PID 4312). See also https://duckdb.org/docs/connect/concurrency".into());
        assert_eq!(error.kind, ErrorKind::Connection);
        assert!(error.message.starts_with(
            "Another program, /usr/bin/python3.12 (PID 4312), has this DuckDB file open."
        ));
        let windows = from_engine("IO Error: Cannot open file \"c:\\a.duckdb\": The process cannot access the file because it is being used by another process.".into());
        assert!(windows.message.starts_with("Another program has this"));
    }

    #[test]
    fn categories_map_to_typed_kinds() {
        for (message, kind, code) in [
            (
                "INTERRUPT Error: Interrupted!",
                ErrorKind::Cancelled,
                Some("INTERRUPT"),
            ),
            (
                "Out of Memory Error: failed to pin block",
                ErrorKind::ResourceLimit,
                Some("Out of Memory"),
            ),
            (
                "Catalog Error: Table with name x does not exist!",
                ErrorKind::Query,
                Some("Catalog"),
            ),
            ("no category", ErrorKind::Query, None),
        ] {
            let error = from_engine(message.into());
            assert_eq!(error.kind, kind);
            assert_eq!(error.vendor_code.as_deref(), code);
            assert_eq!(error.message, message);
        }
    }
}
