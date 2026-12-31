use super::*;
use crate::operation::{Stops, connection_closing, session_lost};
use crate::{
    ExportId, ImportFile, ImportFlow, ImportRead, PlannedImport, TableImportRequest,
    TableImportTarget, count_import_rows, import_failure_row, plan_table_import, read_import_file,
    read_import_rows,
};
use choscordb_export::Cancellation;

const CANCELLED: &str = "Import cancelled";

const IMPORT_PROGRESS_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
const IMPORT_CHUNK_ROWS: usize = 500;
const IMPORT_CHUNKS_IN_FLIGHT: usize = 2;

fn reader_stopped() -> DriverError {
    DriverError::new(ErrorKind::Internal, "The import file reader stopped")
}

fn file_changed() -> DriverError {
    DriverError::new(
        ErrorKind::InvalidInput,
        "The file changed during the import. Start the import again.",
    )
}

fn stream_rows(
    file: &ImportFile,
    plan: &PlannedImport,
    total: u64,
    cancellation: &Cancellation,
    sender: &tokio::sync::mpsc::Sender<Result<EditChunk>>,
) -> bool {
    let mut chunk = Vec::with_capacity(IMPORT_CHUNK_ROWS);
    let mut index = 0_usize;
    let mut delivered = true;
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        read_import_rows(file, &mut |row| {
            if cancellation.is_cancelled() {
                return Err(DriverError::new(ErrorKind::Cancelled, CANCELLED));
            }
            if u64::try_from(index).map_or(true, |rows| rows >= total) {
                return Err(file_changed());
            }
            chunk.push(plan.statement(&row)?);
            index += 1;
            if chunk.len() == IMPORT_CHUNK_ROWS {
                let rows = EditChunk::Rows(std::mem::take(&mut chunk));
                delivered = sender.blocking_send(Ok(rows)).is_ok();
                if !delivered {
                    return Ok(ImportFlow::Stop);
                }
            }
            Ok(ImportFlow::Continue)
        })
    }));
    if !delivered {
        return false;
    }
    let read = match read {
        Ok(Ok(_)) if u64::try_from(index) != Ok(total) => Err(file_changed()),
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(reader_stopped()),
    };
    match read {
        Ok(()) => sender.blocking_send(Ok(EditChunk::Rows(chunk))).is_ok(),
        Err(error) => {
            if let Err(rejected) = sender.blocking_send(Err(error)) {
                drop(rejected);
            }
            false
        }
    }
}

struct RowWriter {
    stream: EditStream,
    end: tokio::sync::mpsc::OwnedPermit<Result<EditChunk>>,
    producer: tokio::task::JoinHandle<bool>,
    total: u64,
}

fn settle(
    summary: Result<EditBatchSummary>,
    cancel_failure: Option<DriverError>,
    all_rows_read: bool,
) -> Result<EditBatchSummary> {
    match (summary, cancel_failure) {
        (Err(error), Some(cancel)) => Err(DriverError {
            message: format!("{} The cancel failed: {}", error.message, cancel.message),
            ..error
        }),
        (Err(error), None) => Err(error),
        (Ok(_), _) if !all_rows_read => Err(reader_stopped()),
        (summary, _) => summary,
    }
}

fn written_rows(summary: &EditBatchSummary) -> u64 {
    let written = summary.affected_rows.iter().filter(|rows| **rows > 0);
    written.count() as u64
}

async fn write_rows(
    connection: &mut dyn Connection,
    import: ExportId,
    writer: RowWriter,
    stops: &Stops,
    events: &EventSink,
) -> Result<u64> {
    let RowWriter {
        stream,
        end,
        mut producer,
        total,
    } = writer;
    let progress = stream.progress.clone();
    let report = |rows| Event::TableImportProgress {
        import,
        rows,
        total,
    };
    let handle = connection.cancellation_handle();
    let mut apply = connection.apply_edit_stream(stream);
    let mut ticks = tokio::time::interval(IMPORT_PROGRESS_INTERVAL);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticks.tick().await;
    let mut end = Some(end);
    let mut produced = false;
    let mut ended = false;
    let mut cancel_sent = false;
    let mut cancel_failure = None;
    let summary = loop {
        tokio::select! {
            biased;
            summary = &mut apply => break summary,
            () = stops.closed() => {
                stops.cancellation.cancel();
                break stops.stop(&*handle, &mut apply).await.map_err(|_| connection_closing());
            }
            () = stops.cancellation.cancelled(), if !cancel_sent => {
                cancel_sent = true;
                end = None;
                cancel_failure = stops.until_closed(handle.cancel()).await.err();
            }
            delivered = &mut producer, if !produced => {
                produced = true;
                if let (Ok(true), Some(permit)) = (delivered, end.take()) {
                    permit.send(Ok(EditChunk::End));
                    ended = true;
                }
            }
            _ = ticks.tick() => send(events, report(progress.statements())).await,
        }
    };
    drop(apply);
    let summary = summary.map_err(|error| {
        crate::edit_outcome::classify(error, ended && progress.statements() == total)
    });
    let reader_ended = produced || producer.await.is_ok();
    let summary = settle(summary, cancel_failure, reader_ended && ended)?;
    send(events, report(progress.statements())).await;
    Ok(written_rows(&summary))
}

async fn remove_new_table(
    connection: &mut dyn Connection,
    drop: &str,
    error: DriverError,
    stops: &Stops,
) -> DriverError {
    if error.kind == ErrorKind::OutcomeUnknown {
        return error;
    }
    match stops.until_closed(execute_ddl(connection, drop)).await {
        Ok(()) => error,
        Err(cleanup) => DriverError {
            message: format!(
                "{} The new table was not removed: {}",
                error.message, cleanup.message
            ),
            ..error
        },
    }
}

async fn import(
    connection: &mut dyn Connection,
    import: ExportId,
    request: TableImportRequest,
    stops: &Stops,
    events: &EventSink,
) -> Result<u64> {
    stops.check(CANCELLED)?;
    let target = match &request.target {
        TableImportTarget::Existing { object } => {
            let cancel = connection.cancellation_handle();
            let inspected = connection.inspect_edit_target(object);
            Some(stops.interruptible(cancel, inspected).await?)
        }
        TableImportTarget::New { .. } => None,
    };
    let file = request.file.clone();
    let (plan, total) = tokio::task::spawn_blocking(move || {
        let preview = read_import_file(&request.file, ImportRead::Preview)?;
        let plan = plan_table_import(&request, target.as_ref(), &preview.columns)?;
        Ok::<_, DriverError>((plan, count_import_rows(&request.file)?))
    })
    .await
    .map_err(|_| reader_stopped())??;
    send(
        events,
        Event::TableImportProgress {
            import,
            rows: 0,
            total,
        },
    )
    .await;
    stops.check(CANCELLED)?;
    if let Some(create) = &plan.create {
        super::sql_file::execute(connection, create, stops).await?;
    }
    let drop = plan.drop.clone();
    let (sender, chunks) = tokio::sync::mpsc::channel(IMPORT_CHUNKS_IN_FLIGHT + 1);
    let end = sender
        .clone()
        .reserve_owned()
        .await
        .map_err(|_| reader_stopped())?;
    let producer_cancellation = stops.cancellation.clone();
    let producer = tokio::task::spawn_blocking(move || {
        stream_rows(&file, &plan, total, &producer_cancellation, &sender)
    });
    let writer = RowWriter {
        stream: EditStream {
            chunks,
            progress: EditProgress::default(),
            cancel: stops.cancellation.edit_cancel(),
        },
        end,
        producer,
        total,
    };
    let written = write_rows(connection, import, writer, stops, events).await;
    match (written, &drop) {
        (Err(error), Some(drop)) => Err(remove_new_table(connection, drop, error, stops).await),
        (written, _) => written,
    }
}

fn with_saved_rows(mut error: DriverError) -> DriverError {
    let known = !matches!(error.kind, ErrorKind::OutcomeUnknown | ErrorKind::Cancelled);
    if known && error.saved_statements == 0 {
        let reason = error.message.trim_end().trim_end_matches('.');
        error.message = format!("{reason}. No rows were saved.");
    }
    error
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    import_id: ExportId,
    request: TableImportRequest,
    stops: &Stops,
    events: &EventSink,
) -> bool {
    let outcome = import(connection, import_id, request, stops, events).await;
    let lost = outcome.as_ref().is_err_and(session_lost);
    let event = match outcome {
        Ok(rows) => Event::TableImportFinished {
            import: import_id,
            rows,
        },
        Err(error) => Event::TableImportFailed {
            import: import_id,
            row: import_failure_row(&error),
            error: with_saved_rows(error),
        },
    };
    send(events, event).await;
    lost
}
