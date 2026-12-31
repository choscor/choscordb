use super::migration_source::{CANCELLED, SourceSender, report, send_message, with_place};
use super::script_backup::{Saved, head, written};
use super::*;
use crate::backup_archive::{ArchiveWriter, Archived};
use crate::migration::{MigrationRequest, SourceMessage};
use crate::operation::{Stops, session_lost};
use std::path::Path;
use tokio::sync::mpsc::Receiver;

const WAITING_CHUNKS: usize = 2;

struct Records<'a> {
    connection: &'a mut dyn Connection,
    script: &'a BackupScript,
    stops: &'a Stops,
    sender: &'a SourceSender,
}

impl Records<'_> {
    async fn send(&mut self, message: SourceMessage) -> Result<()> {
        send_message(self.stops, self.sender, message).await
    }

    async fn dataset(&mut self, source: &str) -> Result<u64> {
        let mut count = 0;
        let mut after = None;
        loop {
            self.stops.check(CANCELLED)?;
            let handle = self.connection.cancellation_handle();
            let chunk = self.connection.read_records(source, after);
            let chunk = self.stops.interruptible(handle, chunk).await?;
            if chunk.records > 0 {
                count += chunk.records;
                self.send(SourceMessage::Steps(chunk.step, chunk.records))
                    .await?;
            }
            after = chunk.next;
            if after.is_none() {
                self.send(SourceMessage::TableEnd(count)).await?;
                return Ok(count);
            }
        }
    }

    async fn all(&mut self) -> Result<Vec<(String, u64)>> {
        let mut counts = Vec::new();
        for object in &self.script.objects {
            if let Some(rows) = &object.rows {
                let count = self.dataset(&rows.source).await;
                let count = count.map_err(|error| with_place(error, &object.label))?;
                counts.push((object.label.clone(), count));
            }
        }
        self.send(SourceMessage::End).await?;
        Ok(counts)
    }
}

fn write(
    mut archive: ArchiveWriter,
    mut messages: Receiver<Result<SourceMessage>>,
) -> Archived<bool> {
    loop {
        match messages.blocking_recv() {
            Some(Ok(SourceMessage::Steps(step, records))) => archive.rows(step, records)?,
            Some(Ok(SourceMessage::TableEnd(records))) => archive.end_table(records)?,
            Some(Ok(SourceMessage::End)) => return archive.finish().map(|()| true),
            _ => return Ok(false),
        }
    }
}

pub(super) async fn write_file(
    connection: &mut dyn Connection,
    product: &str,
    script: BackupScript,
    file: &Path,
    stops: &Stops,
) -> Result<Saved> {
    let (sender, messages) = mpsc::channel(WAITING_CHUNKS);
    let head = head(product, &script);
    let file = file.to_owned();
    let writer =
        tokio::task::spawn_blocking(move || write(ArchiveWriter::create(&file, &head)?, messages));
    let mut records = Records {
        connection,
        script: &script,
        stops,
        sender: &sender,
    };
    let read = records.all().await;
    drop(sender);
    let whole = writer
        .await
        .map_err(|_| DriverError::new(ErrorKind::Internal, "The backup file writer stopped."))?
        .map_err(written)?;
    let tables = read?;
    if !whole {
        return Err(written("The backup file is incomplete.".to_owned()));
    }
    Ok(Saved {
        tables,
        left_out: script.left_out,
    })
}

async fn copy(
    connection: &mut dyn Connection,
    product: &str,
    request: &MigrationRequest,
    stops: &Stops,
    sender: &SourceSender,
) -> Result<()> {
    stops.check(CANCELLED)?;
    let objects: Vec<_> = request
        .tables
        .iter()
        .map(|table| ObjectId(table.object_id.clone()))
        .collect();
    let handle = connection.cancellation_handle();
    let script = stops
        .interruptible(handle, connection.copy_script(&objects))
        .await?;
    if !script.left_out.is_empty() {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            format!("ChoscorDB cannot copy {}.", script.left_out.join("; ")),
        ));
    }
    let mut records = Records {
        connection,
        script: &script,
        stops,
        sender,
    };
    records
        .send(SourceMessage::Head(head(product, &script)))
        .await?;
    records.all().await.map(drop)
}

pub(super) async fn run_copy(
    connection: &mut dyn Connection,
    product: &str,
    request: &MigrationRequest,
    stops: &Stops,
    sender: SourceSender,
) -> bool {
    let outcome = copy(connection, product, request, stops, &sender).await;
    let lost = outcome.as_ref().is_err_and(session_lost);
    report(outcome, stops, &sender).await;
    lost
}
