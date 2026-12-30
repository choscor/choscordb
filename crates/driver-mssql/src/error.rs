use choscordb_driver_api::{DriverError, ErrorKind, ServerAddress};
use choscordb_tls_material::TlsPolicy;
use mssql_tds::error::{Error, SqlErrorInfo};

const MAX_REPORTED_ERRORS: usize = 5;
const LOCK_TIMEOUT: u32 = 1222;
const FATAL_CLASS: i32 = 20;

pub(crate) fn kind(number: u32, class: i32) -> ErrorKind {
    match number {
        18452 | 18456 | 18470 | 18486..=18488 => ErrorKind::Authentication,
        4060 | 40613 | 40615 => ErrorKind::Connection,
        LOCK_TIMEOUT => ErrorKind::Timeout,
        _ if class >= FATAL_CLASS => ErrorKind::Disconnected,
        _ => ErrorKind::Query,
    }
}

fn describe(error: &SqlErrorInfo) -> String {
    let message = error.message.trim_end();
    let line = error.line_number.filter(|line| *line > 0);
    match (
        error.proc_name.as_deref().filter(|name| !name.is_empty()),
        line,
    ) {
        (Some(procedure), Some(line)) => format!("{message} ({procedure}, line {line})"),
        (None, Some(line)) if line > 1 => format!("{message} (line {line})"),
        _ => message.to_owned(),
    }
}

fn server_error(errors: &[SqlErrorInfo]) -> DriverError {
    let Some(first) = errors.first() else {
        return DriverError::new(ErrorKind::Query, "SQL Server reported an unknown error");
    };
    let text = errors
        .iter()
        .take(MAX_REPORTED_ERRORS)
        .map(describe)
        .collect::<Vec<_>>()
        .join("\n");
    DriverError::new(kind(first.number, first.class), text).with_code(first.number.to_string())
}

pub(crate) fn from_tds(error: Error) -> DriverError {
    let kind = match &error {
        Error::SqlServerError { diagnostics } => return server_error(&diagnostics.errors),
        Error::Io(_)
        | Error::ConnectionClosed(_)
        | Error::SessionRecoveryFailed { .. }
        | Error::SessionNotRecoverable(_)
        | Error::ReconnectionValidationFailed(_)
        | Error::ConnectionResetNotAcknowledged => ErrorKind::Disconnected,
        Error::Redirection { .. } | Error::ConnectionError(_) => ErrorKind::Connection,
        Error::TlsError(_)
        | Error::TlsHandshakeError { .. }
        | Error::CertificateNotFound { .. }
        | Error::InvalidCertificateFormat { .. }
        | Error::CertificateExpired
        | Error::CertificateMismatch
        | Error::CertificateFileIoError { .. }
        | Error::NoServerCertificate => ErrorKind::Tls,
        Error::TimeoutError(_) => ErrorKind::Timeout,
        Error::OperationCancelledError(_) => ErrorKind::Cancelled,
        Error::Security(_) | Error::TokenAcquisitionCancelled => ErrorKind::Authentication,
        Error::TypeConversionError(_)
        | Error::EncodedValueTooLong { .. }
        | Error::TvpCellSerialization { .. } => ErrorKind::InvalidInput,
        Error::UnimplementedFeature { .. }
        | Error::UnsupportedEncoding { .. }
        | Error::ColumnEncryptionError(_) => ErrorKind::Unsupported,
        Error::ProtocolError(_)
        | Error::UsageError(_)
        | Error::ImplementationError(_)
        | Error::BulkCopyError(_) => ErrorKind::Internal,
    };
    DriverError::new(kind, error.to_string())
}

pub(crate) fn while_connecting(
    error: Error,
    tls: &TlsPolicy,
    server: &ServerAddress,
) -> DriverError {
    match &error {
        Error::Io(cause) => return server.connection_failure(cause),
        Error::ConnectionError(text) => return server.text_failure(text),
        Error::ConnectionClosed(_) => return server.closed_early(),
        Error::TimeoutError(_) => return server.timed_out(),
        Error::ProtocolError(text) => return server.text_failure(text),
        _ => {}
    }
    let mut error = from_tds(error);
    if error.kind == ErrorKind::Tls {
        return tls.handshake_failure(&error.message);
    }
    if error.kind == ErrorKind::Disconnected {
        error.kind = ErrorKind::Connection;
    }
    error
}

pub(crate) fn cancelled() -> DriverError {
    DriverError::new(ErrorKind::Cancelled, "SQL Server query cancelled")
}

pub(crate) fn timed_out() -> DriverError {
    DriverError::new(ErrorKind::Timeout, "SQL Server query timed out")
}

pub(crate) fn closed() -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        "The SQL Server connection is closed",
    )
}

pub(crate) fn worker_failed() -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        "The SQL Server worker stopped unexpectedly",
    )
}

pub(crate) fn invalid(message: &str) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

pub(crate) fn unreadable(what: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Internal,
        format!("SQL Server returned {what} that ChoscorDB cannot read"),
    )
}

pub(crate) fn stale(what: &str) -> DriverError {
    DriverError::new(
        ErrorKind::StaleHandle,
        format!("The SQL Server {what} no longer exists"),
    )
}

pub(crate) fn schema_limit() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "Result schema exceeds memory budget",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::ServerRoute;

    fn info(number: u32, class: i32, message: &str, line: i32, procedure: &str) -> SqlErrorInfo {
        SqlErrorInfo {
            diagnostic_ordinal: 0,
            parameter_set: None,
            message: message.into(),
            state: 1,
            class,
            number,
            server_name: None,
            proc_name: Some(procedure.into()),
            line_number: Some(line),
        }
    }

    #[test]
    fn numbers_select_a_kind_and_become_the_code() {
        for (number, class, expected) in [
            (208, 16, ErrorKind::Query),
            (18456, 14, ErrorKind::Authentication),
            (4060, 11, ErrorKind::Connection),
            (1222, 16, ErrorKind::Timeout),
            (596, 21, ErrorKind::Disconnected),
        ] {
            let error = server_error(&[info(number, class, "message", 1, "")]);
            assert_eq!(error.kind, expected, "{number}");
            assert_eq!(error.vendor_code, Some(number.to_string()));
            assert_eq!(error.message, "message");
        }
    }

    #[test]
    fn the_text_names_the_place_and_keeps_related_errors() {
        let error = server_error(&[
            info(2627, 14, "Duplicate key.", 4, "dbo.save"),
            info(3621, 0, "The statement has been terminated.", 3, ""),
        ]);
        assert_eq!(
            error.message,
            "Duplicate key. (dbo.save, line 4)\nThe statement has been terminated. (line 3)"
        );
    }

    #[test]
    fn transport_failures_are_connection_failures_during_login() {
        let refused = || Error::Io(std::io::ErrorKind::ConnectionReset.into());
        assert_eq!(from_tds(refused()).kind, ErrorKind::Disconnected);
        let server = ServerAddress::new("SQL Server", "db.example", 1433, ServerRoute::Direct);
        assert_eq!(
            while_connecting(refused(), &TlsPolicy::default(), &server).kind,
            ErrorKind::Connection
        );
        let late = Error::TimeoutError(mssql_tds::error::TimeoutErrorType::String("late".into()));
        let late = while_connecting(late, &TlsPolicy::default(), &server);
        assert_eq!(late.kind, ErrorKind::Timeout);
        assert!(late.message.contains("did not answer in time"));
        assert_eq!(from_tds(Error::CertificateExpired).kind, ErrorKind::Tls);
    }
}
