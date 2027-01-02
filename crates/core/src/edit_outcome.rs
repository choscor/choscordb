use choscordb_driver_api::{
    Connection, DriverError, EditBatch, EditBatchSummary, EditStream, ErrorKind, Result,
};
use tokio::sync::watch;

const UNKNOWN: &str =
    "The connection was lost while the server saved the changes. The server can have the changes.";

pub(crate) fn unknown() -> DriverError {
    DriverError::new(ErrorKind::OutcomeUnknown, UNKNOWN)
}

fn lost(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Disconnected
            | ErrorKind::Connection
            | ErrorKind::Timeout
            | ErrorKind::Tls
            | ErrorKind::Io
    )
}

pub(crate) fn classify(error: DriverError, all_statements_ran: bool) -> DriverError {
    if all_statements_ran && lost(error.kind) {
        unknown()
    } else {
        error
    }
}

pub(crate) async fn apply(
    connection: &mut dyn Connection,
    batch: EditBatch,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<EditBatchSummary> {
    let total = batch.statements.len() as u64;
    let stream = EditStream::from(batch);
    let progress = stream.progress.clone();
    tokio::select! {
        biased;
        () = crate::operation::signalled(shutdown) => Err(unknown()),
        result = connection.apply_edit_stream(stream) => {
            result.map_err(|error| {
                let error = classify(error, progress.statements() == total);
                if error.kind == ErrorKind::OutcomeUnknown {
                    error
                } else {
                    error.with_nothing_saved(total as usize)
                }
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_lost_after_the_last_statement_has_an_unknown_outcome() {
        for kind in [
            ErrorKind::Disconnected,
            ErrorKind::Connection,
            ErrorKind::Timeout,
            ErrorKind::Tls,
            ErrorKind::Io,
        ] {
            let error = classify(DriverError::new(kind, "lost"), true);
            assert_eq!(error.kind, ErrorKind::OutcomeUnknown);
            assert_eq!(error.message, UNKNOWN);
            assert_eq!(classify(DriverError::new(kind, "lost"), false).kind, kind);
        }
    }

    #[test]
    fn an_answer_of_the_server_is_a_known_outcome() {
        for kind in [
            ErrorKind::Query,
            ErrorKind::Cancelled,
            ErrorKind::InvalidInput,
        ] {
            assert_eq!(classify(DriverError::new(kind, "refused"), true).kind, kind);
        }
    }
}
