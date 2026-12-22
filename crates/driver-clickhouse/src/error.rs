use choscordb_driver_api::{DriverError, ErrorKind, ServerAddress};

pub(crate) const UNKNOWN_DATABASE: u32 = 81;
pub(crate) const SESSION_NOT_FOUND: u32 = 372;
pub(crate) const INVALID_SESSION_TIMEOUT: u32 = 374;
pub(crate) const NOTHING_TO_KILL: u32 = 785;
const MARKER: &str = "DB::Exception:";
const MAX_MESSAGE: usize = 8 * 1024;

fn kind(code: u32) -> ErrorKind {
    match code {
        192..=194 | 516 => ErrorKind::Authentication,
        159 => ErrorKind::Timeout,
        394 => ErrorKind::Cancelled,
        _ => ErrorKind::Query,
    }
}

pub(crate) fn has_code(error: &DriverError, code: u32) -> bool {
    error
        .vendor_code
        .as_deref()
        .is_some_and(|found| found.parse() == Ok(code))
}

pub(crate) fn exception(text: &str) -> Option<DriverError> {
    let (code, rest) = text.split_once("Code: ")?.1.split_once('.')?;
    let code: u32 = code.trim().parse().ok()?;
    let message = rest.trim_start().strip_prefix(MARKER)?.trim();
    let message = message
        .rsplit_once(" (version ")
        .map_or(message, |(message, _)| message)
        .trim_end();
    let end = message
        .char_indices()
        .map(|(index, _)| index)
        .find(|index| *index >= MAX_MESSAGE);
    let shown = end.and_then(|end| message.get(..end)).unwrap_or(message);
    Some(DriverError::new(kind(code), shown).with_code(code.to_string()))
}

pub(crate) fn refused(server: &ServerAddress, body: &str) -> DriverError {
    exception(body).unwrap_or_else(|| {
        let text = body
            .split_whitespace()
            .take(40)
            .collect::<Vec<_>>()
            .join(" ");
        let mut failure = server.text_failure("");
        if !text.is_empty() {
            failure.message = format!("{} The server says: {text}", failure.message);
        }
        failure
    })
}

pub(crate) fn cancelled() -> DriverError {
    DriverError::new(ErrorKind::Cancelled, "ClickHouse query cancelled")
}

pub(crate) fn timed_out() -> DriverError {
    DriverError::new(ErrorKind::Timeout, "ClickHouse query timed out")
}

pub(crate) fn closed() -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        "The ClickHouse connection is closed",
    )
}

pub(crate) fn lost(detail: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        format!("The connection to ClickHouse ended: {detail}"),
    )
}

pub(crate) fn session_ended() -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        "The server ended the idle connection. Its settings, temporary tables and current database are lost. Connect again.",
    )
}

pub(crate) fn no_transactions() -> DriverError {
    DriverError::new(
        ErrorKind::Unsupported,
        "ClickHouse has no transactions. Each statement takes effect immediately.",
    )
}

pub(crate) fn unreadable(what: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        format!("ClickHouse returned {what} that ChoscorDB cannot read"),
    )
}

pub(crate) fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

pub(crate) fn unsupported(message: &str) -> DriverError {
    DriverError::new(ErrorKind::Unsupported, message)
}

pub(crate) fn stale(what: &str) -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        format!("The ClickHouse {what} no longer exists"),
    )
}

pub(crate) fn schema_limit() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "Result schema exceeds memory budget",
    )
}

pub(crate) fn over_budget() -> DriverError {
    DriverError::new(ErrorKind::ResourceLimit, "Result exceeds the memory budget")
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::ServerRoute;

    #[test]
    fn exceptions_keep_the_text_and_the_code() {
        let error = exception(
            "Code: 62. DB::Exception: Syntax error (at 1). (SYNTAX_ERROR) (version 26.12.3.7 (official build))\n",
        )
        .unwrap();
        assert_eq!(error.kind, ErrorKind::Query);
        assert_eq!(error.message, "Syntax error (at 1). (SYNTAX_ERROR)");
        assert!(has_code(&error, 62));
        assert!(exception("Code: many. DB::Exception: x").is_none());
        for (code, expected) in [
            (516, ErrorKind::Authentication),
            (159, ErrorKind::Timeout),
            (394, ErrorKind::Cancelled),
        ] {
            let error = exception(&format!("Code: {code}. DB::Exception: x")).unwrap();
            assert_eq!(error.kind, expected);
        }
    }

    #[test]
    fn other_answers_name_the_server_and_its_text() {
        let server = ServerAddress::new("ClickHouse", "db.example", 9000, ServerRoute::Direct);
        let error = refused(&server, "Port 9000 is for clickhouse-client\r\nprogram");
        assert_eq!(error.kind, ErrorKind::Connection);
        assert!(
            error
                .message
                .starts_with("db.example:9000 did not answer as ClickHouse.")
        );
        assert!(
            error
                .message
                .ends_with("The server says: Port 9000 is for clickhouse-client program")
        );
    }
}
