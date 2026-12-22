use choscordb_driver_api::{DriverError, ErrorKind};

pub(crate) const CANCELLED_CODE: i32 = 1013;

const CLIENT_MISSING: &str = "Oracle Instant Client is not installed or cannot be loaded. Install Oracle Instant Client 19 or later and add its folder to the library search path, then connect again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Database(i32),
    Client(u32),
    Driver,
}

fn client_code(message: &str) -> Option<u32> {
    message.strip_prefix("DPI-")?.get(..4)?.parse().ok()
}

pub(crate) fn source(code: i32, message: &str) -> Source {
    match (code, client_code(message)) {
        (0, Some(client)) => Source::Client(client),
        (0, None) => Source::Driver,
        (code, _) => Source::Database(code),
    }
}

pub(crate) fn kind(source: Source) -> ErrorKind {
    match source {
        Source::Database(1013) => ErrorKind::Cancelled,
        Source::Database(1017 | 1004 | 1005 | 1045 | 28000 | 28001 | 28009 | 28040 | 1031) => {
            ErrorKind::Authentication
        }
        Source::Database(28759 | 28860 | 28862 | 28864 | 29002 | 29003 | 29024 | 29039 | 29040) => {
            ErrorKind::Tls
        }
        Source::Database(3113 | 3114 | 3135 | 12537 | 12547 | 12152 | 12571) => {
            ErrorKind::Disconnected
        }
        Source::Database(12170 | 12535) => ErrorKind::Timeout,
        Source::Database(12500..=12699) => ErrorKind::Connection,
        Source::Database(_) => ErrorKind::Query,
        Source::Client(1067) => ErrorKind::Timeout,
        Source::Client(1010 | 1080) => ErrorKind::Disconnected,
        Source::Client(1047 | 1072) => ErrorKind::Unsupported,
        Source::Client(_) | Source::Driver => ErrorKind::Internal,
    }
}

pub(crate) fn driver_error(code: i32, message: &str) -> DriverError {
    let source = source(code, message);
    let text = match source {
        Source::Client(1047) => format!("{CLIENT_MISSING} ({})", first_line(message)),
        Source::Client(1072) => format!(
            "The installed Oracle Client is too old. Install Oracle Instant Client 19 or later. ({})",
            first_line(message)
        ),
        Source::Database(28864) => format!(
            "The server closed the SSL connection. Check that the port accepts SSL, or turn off Use SSL. ({})",
            first_line(message)
        ),
        Source::Database(29002 | 29003) => format!(
            "The server certificate does not match the host name, or it is expired. Check the host, or choose the Verify CA mode. ({})",
            first_line(message)
        ),
        Source::Database(29024) => format!(
            "The Oracle Client does not trust the server certificate. Check that the certificate is not expired, and add its authority to the wallet of the Oracle Client. ({})",
            first_line(message)
        ),
        _ => message.trim_end().to_owned(),
    };
    let error = DriverError::new(kind(source), text);
    match source {
        Source::Database(code) => error.with_code(format!("ORA-{code:05}")),
        Source::Client(code) => error.with_code(format!("DPI-{code:04}")),
        Source::Driver => error,
    }
}

fn first_line(message: &str) -> &str {
    message.lines().next().unwrap_or(message)
}

pub(crate) fn from_oracle(error: oracle::Error) -> DriverError {
    match error.db_error() {
        Some(db) => driver_error(db.code(), db.message()),
        None => DriverError::new(ErrorKind::Internal, format!("Oracle driver error: {error}")),
    }
}

pub(crate) fn is_cancel(error: &oracle::Error) -> bool {
    error
        .db_error()
        .is_some_and(|db| db.code() == CANCELLED_CODE)
}

pub(crate) fn worker_failed() -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        "The Oracle worker stopped unexpectedly",
    )
}

pub(crate) fn closed() -> DriverError {
    DriverError::new(ErrorKind::Disconnected, "The Oracle connection is closed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_codes_map_to_typed_kinds() {
        for (code, expected) in [
            (942, ErrorKind::Query),
            (1013, ErrorKind::Cancelled),
            (1017, ErrorKind::Authentication),
            (28000, ErrorKind::Authentication),
            (12541, ErrorKind::Connection),
            (12514, ErrorKind::Connection),
            (12505, ErrorKind::Connection),
            (12170, ErrorKind::Timeout),
            (3113, ErrorKind::Disconnected),
            (28864, ErrorKind::Tls),
            (29024, ErrorKind::Tls),
        ] {
            let error = driver_error(code, "ORA-xxxxx: message");
            assert_eq!(error.kind, expected, "ORA-{code}");
            assert_eq!(error.vendor_code, Some(format!("ORA-{code:05}")));
        }
    }

    #[test]
    fn a_port_without_ssl_gives_an_actionable_error() {
        let error = driver_error(28864, "ORA-28864: SSL connection closed gracefully");
        assert!(error.message.contains("Check that the port accepts SSL"));
        assert!(error.message.contains("ORA-28864"));
    }

    #[test]
    fn a_refused_server_certificate_names_the_check_that_failed() {
        for (code, text) in [
            (29002, "does not match the host name"),
            (29024, "does not trust the server certificate"),
        ] {
            let error = driver_error(code, &format!("ORA-{code}: detail"));
            assert_eq!(error.kind, ErrorKind::Tls);
            assert!(error.message.contains(text), "{}", error.message);
            assert!(error.message.contains(&format!("ORA-{code}")));
        }
    }

    #[test]
    fn a_missing_instant_client_is_a_typed_actionable_error() {
        let error = driver_error(
            0,
            "DPI-1047: Cannot locate a 64-bit Oracle Client library: \"dlopen(libclntsh.dylib) failed\"\nSee help",
        );
        assert_eq!(error.kind, ErrorKind::Unsupported);
        assert_eq!(error.vendor_code.as_deref(), Some("DPI-1047"));
        assert!(
            error
                .message
                .starts_with("Oracle Instant Client is not installed")
        );
        assert!(error.message.contains("DPI-1047: Cannot locate"));
        assert!(!error.message.contains("See help"));
    }

    #[test]
    fn client_codes_map_to_typed_kinds() {
        assert_eq!(
            driver_error(0, "DPI-1067: call timeout of 5 ms exceeded").kind,
            ErrorKind::Timeout
        );
        assert_eq!(
            driver_error(0, "DPI-1010: not connected").kind,
            ErrorKind::Disconnected
        );
        assert_eq!(
            driver_error(
                0,
                "DPI-1072: the Oracle Client library version is unsupported"
            )
            .kind,
            ErrorKind::Unsupported
        );
        assert_eq!(source(0, "no code here"), Source::Driver);
        assert_eq!(driver_error(0, "no code here").vendor_code, None);
    }
}
