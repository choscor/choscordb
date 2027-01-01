use super::*;
use crate::operation::{Stops, connection_closing, session_lost};
use crate::sql_file_machine::{SqlFileEvent, SqlFilePhase, step};
use crate::{
    ExportId, MAX_SQL_FILE_ERRORS, SQL_FILE_PROGRESS_STATEMENTS, SQL_FILE_READ_BYTES, SqlFileMode,
    SqlFileRun, SqlFileSplitter,
};
use tokio::io::AsyncReadExt;

#[derive(Default)]
struct Tally {
    statements: u64,
    failed: u64,
    bytes: u64,
    total_bytes: u64,
    errors: Vec<String>,
}

const CANCELLED: &str = "The SQL file run was cancelled.";
const RAN_STAYS: &str =
    "The statements before it stay in the database, so remove them from the file.";
const DISCARDED: &str = "The database rolls back the transaction.";

fn file_error(error: std::io::Error) -> DriverError {
    DriverError::new(
        ErrorKind::InvalidInput,
        format!(
            "The SQL file cannot be read. {}",
            choscordb_driver_api::disk_failure(&error)
        ),
    )
}

pub(super) async fn execute(
    connection: &mut dyn Connection,
    sql: &str,
    stops: &Stops,
) -> Result<()> {
    let handle = connection.cancellation_handle();
    stops
        .interruptible(handle, execute_ddl(connection, sql))
        .await
}

fn event_of(error: &DriverError) -> SqlFileEvent {
    match error.kind {
        _ if session_lost(error) => SqlFileEvent::Lost,
        ErrorKind::Cancelled => SqlFileEvent::Stopped,
        _ => SqlFileEvent::Refused,
    }
}

fn with_note(error: DriverError, note: &str) -> DriverError {
    DriverError {
        message: format!("{}. {note}", error.message.trim_end_matches(['.', ' '])),
        ..error
    }
}

fn keeps_ran_statements(mode: SqlFileMode, ran: u64, lost: bool) -> bool {
    mode != SqlFileMode::Transaction && ran > 0 && !lost
}

async fn progress(events: &EventSink, run: ExportId, tally: &Tally) {
    send(
        events,
        Event::SqlFileProgress {
            run,
            statements: tally.statements,
            failed: tally.failed,
            bytes: tally.bytes,
            total_bytes: tally.total_bytes,
        },
    )
    .await
}

async fn run_statements(
    connection: &mut dyn Connection,
    run: ExportId,
    request: &SqlFileRun,
    stops: &Stops,
    events: &EventSink,
    tally: &mut Tally,
) -> Result<()> {
    let mut file = tokio::fs::File::open(&request.file)
        .await
        .map_err(file_error)?;
    tally.total_bytes = file.metadata().await.map_err(file_error)?.len();
    let mut splitter = SqlFileSplitter::new(request.dialect);
    let mut read_size = SQL_FILE_READ_BYTES;
    let mut buffer = Vec::new();
    loop {
        stops.check(CANCELLED)?;
        buffer.clear();
        let read = (&mut file)
            .take(read_size as u64)
            .read_to_end(&mut buffer)
            .await
            .map_err(file_error)?;
        tally.bytes += read as u64;
        let at_end = read == 0;
        let statements = splitter.push(&buffer, at_end).map_err(|error| {
            DriverError::new(
                ErrorKind::InvalidInput,
                format!("Line {}: {}", error.line, error.message),
            )
        })?;
        read_size = if statements.is_empty() && !at_end {
            read_size.saturating_mul(2)
        } else {
            SQL_FILE_READ_BYTES
        };
        for statement in statements {
            stops.check(CANCELLED)?;
            run_statement(connection, &statement, request.mode, stops, tally).await?;
            if (tally.statements + tally.failed).is_multiple_of(SQL_FILE_PROGRESS_STATEMENTS) {
                progress(events, run, tally).await;
            }
        }
        progress(events, run, tally).await;
        if at_end {
            return Ok(());
        }
    }
}

async fn run_statement(
    connection: &mut dyn Connection,
    statement: &crate::SqlFileStatement,
    mode: SqlFileMode,
    stops: &Stops,
    tally: &mut Tally,
) -> Result<()> {
    let Err(mut error) = execute(connection, &statement.sql, stops).await else {
        tally.statements += 1;
        return Ok(());
    };
    let event = event_of(&error);
    if event != SqlFileEvent::Stopped {
        error.message = format!("Line {}: {}", statement.line, error.message);
    }
    if step(mode, SqlFilePhase::Running, event) != Some(SqlFilePhase::Running) {
        return Err(error);
    }
    tally.failed += 1;
    if tally.errors.len() < MAX_SQL_FILE_ERRORS {
        tally.errors.push(error.message);
    }
    Ok(())
}

async fn check_transaction(
    connection: &mut dyn Connection,
    request: &SqlFileRun,
    stops: &Stops,
) -> Result<()> {
    stops.check(CANCELLED)?;
    if request.mode != SqlFileMode::Transaction {
        return Ok(());
    }
    if !request.dialect.has_transactions() {
        return Err(DriverError::new(
            ErrorKind::Unsupported,
            "This database has no transactions, so the SQL file cannot run in one. No statement ran.",
        ));
    }
    match stops.until_closed(connection.transaction_state()).await? {
        Some(true) => Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Commit or roll back the open transaction before you run the SQL file. No statement ran.",
        )),
        _ => Ok(()),
    }
}

async fn run_file(
    connection: &mut dyn Connection,
    run: ExportId,
    request: &SqlFileRun,
    stops: &Stops,
    events: &EventSink,
    tally: &mut Tally,
) -> Result<()> {
    check_transaction(connection, request, stops).await?;
    let mut phase = SqlFilePhase::Ready;
    let mut event = SqlFileEvent::Start;
    let mut failure = None;
    loop {
        phase = step(request.mode, phase, event).ok_or_else(|| {
            DriverError::new(
                ErrorKind::Internal,
                format!("Could not continue the SQL file run after {phase:?} and {event:?}."),
            )
        })?;
        let work = match phase {
            SqlFilePhase::Beginning => execute(connection, "BEGIN", stops).await,
            SqlFilePhase::Running => {
                run_statements(connection, run, request, stops, events, tally).await
            }
            SqlFilePhase::Committing => stops.until_closed(connection.commit()).await,
            SqlFilePhase::RollingBack => stops.until_closed(connection.rollback()).await,
            SqlFilePhase::Ready | SqlFilePhase::Finished => return Ok(()),
            SqlFilePhase::Failed | SqlFilePhase::Lost | SqlFilePhase::Unknown => {
                return Err(failure.unwrap_or_else(connection_closing));
            }
        };
        event = match work.as_ref().map_err(event_of) {
            Ok(()) => SqlFileEvent::Done,
            Err(SqlFileEvent::Refused) if phase == SqlFilePhase::Running => SqlFileEvent::Stopped,
            Err(event) => event,
        };
        failure = after(request.mode, phase, event, work, failure);
    }
}

fn after(
    mode: SqlFileMode,
    phase: SqlFilePhase,
    event: SqlFileEvent,
    work: Result<()>,
    failure: Option<DriverError>,
) -> Option<DriverError> {
    match (phase, event, work, failure) {
        (SqlFilePhase::RollingBack, SqlFileEvent::Done, _, Some(first)) => {
            Some(with_note(first, "The transaction was rolled back."))
        }
        (SqlFilePhase::RollingBack, SqlFileEvent::Refused, Err(rollback), Some(first)) => {
            Some(with_note(
                first,
                &format!("Could not roll back the transaction: {}", rollback.message),
            ))
        }
        (SqlFilePhase::RollingBack, SqlFileEvent::Lost, Err(lost), Some(first)) => {
            let message = with_note(first, &lost.message).message;
            Some(with_note(DriverError { message, ..lost }, DISCARDED))
        }
        (SqlFilePhase::Committing, SqlFileEvent::Lost, ..) => Some(crate::edit_outcome::unknown()),
        (_, SqlFileEvent::Lost, Err(error), _) if mode == SqlFileMode::Transaction => {
            Some(with_note(error, DISCARDED))
        }
        (_, _, Err(error), _) => Some(error),
        (_, _, Ok(()), failure) => failure,
    }
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    run_id: ExportId,
    request: SqlFileRun,
    stops: &Stops,
    events: &EventSink,
) -> bool {
    let mut tally = Tally::default();
    let outcome = run_file(connection, run_id, &request, stops, events, &mut tally).await;
    let lost = outcome.as_ref().is_err_and(session_lost);
    let event = match outcome {
        Ok(()) => Event::SqlFileFinished {
            run: run_id,
            statements: tally.statements,
            failed: tally.failed,
            errors: tally.errors,
        },
        Err(error) => Event::SqlFileFailed {
            run: run_id,
            statements: tally.statements,
            error: if keeps_ran_statements(request.mode, tally.statements, lost) {
                with_note(error, RAN_STAYS)
            } else {
                error
            },
        },
    };
    send(events, event).await;
    lost
}
