use super::backup::Output;
use super::migration_session::{
    cell_text, check_character_set, check_no_transaction, find_row, first_row,
};
use super::new_objects::{CopySteps, NewObjects, perform};
use super::*;
use crate::backup_archive::{
    ArchiveHead, ArchiveLine, ArchiveReader, Archived, ArchivedObject, check_archive,
};
use crate::backup_machine::BackupEvent;
use crate::migration::plan::Product;
use crate::migration_machine::MigrationPhase;
use crate::operation::{Stops, connection_closing, session_lost};
use std::path::PathBuf;
use tokio::sync::mpsc::Receiver;

const WAITING_LINES: usize = 4;
const CANCELLED: &str = "The restore was cancelled.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptRestore {
    pub file: PathBuf,
    pub tables_only: bool,
}

fn refused(message: impl Into<String>) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

fn damaged() -> DriverError {
    DriverError::new(ErrorKind::Io, "The backup file changed during the restore.")
}

fn scope_query(driver: GridEditDriver) -> &'static str {
    match driver {
        GridEditDriver::Oracle => "SELECT SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') FROM dual",
        GridEditDriver::SqlServer => "SELECT CONVERT(nvarchar(128), DB_NAME())",
        _ => "SELECT currentDatabase()",
    }
}

pub(super) struct Restore<'a, 'b> {
    pub(super) connection: &'a mut dyn Connection,
    pub(super) product: Product,
    pub(super) request: &'a ScriptRestore,
    pub(super) stops: &'a Stops,
    pub(super) output: &'a mut Output<'b>,
}

struct Target<'a, 'b> {
    restore: Restore<'a, 'b>,
    head: ArchiveHead,
    lines: Option<Receiver<Archived<ArchiveLine>>>,
    objects: NewObjects,
    counts: Vec<u64>,
}

pub(super) struct Restored {
    pub(super) outcome: Result<()>,
    pub(super) event: BackupEvent,
}

fn send_lines(mut reader: ArchiveReader, sender: &mpsc::Sender<Archived<ArchiveLine>>) {
    loop {
        let line = reader.next_line();
        let last = matches!(line, Err(_) | Ok(ArchiveLine::End { .. }));
        if sender.blocking_send(line).is_err() || last {
            return;
        }
    }
}

impl Target<'_, '_> {
    async fn open(&mut self) -> Result<()> {
        let path = self.restore.request.file.clone();
        let cancellation = self.restore.stops.cancellation.clone();
        let checking = tokio::task::spawn_blocking(move || {
            let head = check_archive(&path, &cancellation)?;
            let reader = ArchiveReader::open(&path)?;
            Archived::Ok((head, reader))
        });
        let checking = async {
            checking.await.map_err(|_| {
                DriverError::new(ErrorKind::Internal, "The backup file reader stopped.")
            })
        };
        let (head, reader) = self
            .restore
            .stops
            .until_closed(checking)
            .await?
            .map_err(refused)?;
        self.restore.stops.check(CANCELLED)?;
        if head != reader.head {
            return Err(damaged());
        }
        self.head = head;
        let (sender, lines) = mpsc::channel(WAITING_LINES);
        tokio::task::spawn_blocking(move || send_lines(reader, &sender));
        self.lines = Some(lines);
        Ok(())
    }

    async fn check_place(&mut self) -> Result<()> {
        let Restore {
            connection,
            product,
            stops,
            ..
        } = &mut self.restore;
        if self.head.product != product.id {
            let from = crate::BackupFamily::from_driver(&self.head.product);
            return Err(refused(format!(
                "This backup is from {}. Choose a connection of the same product.",
                from.map_or(self.head.product.as_str(), |family| family.client())
            )));
        }
        check_no_transaction(&mut **connection, ("connection", "restore a backup"), stops).await?;
        check_character_set(&mut **connection, product.driver, stops).await?;
        let row = first_row(&mut **connection, scope_query(product.driver), stops).await?;
        let scope = cell_text(row.first())?;
        if self.head.names_scope && scope != self.head.scope {
            let place = if product.driver == GridEditDriver::Oracle {
                "schema"
            } else {
                "database"
            };
            return Err(refused(format!(
                "A part of this backup names the {place} {}. Restore into a {place} with that name. The connection uses {scope}.",
                self.head.scope
            )));
        }
        Ok(())
    }

    async fn check_free(&mut self) -> Result<()> {
        for object in &self.head.objects {
            let Some(taken) = &object.taken else {
                continue;
            };
            let found = find_row(self.restore.connection, taken, self.restore.stops).await?;
            if found.is_some() {
                return Err(refused(format!(
                    "The database already has {}. Rename or drop it, or restore into an empty database.",
                    object.label
                )));
            }
        }
        Ok(())
    }

    async fn read(&mut self) -> Result<()> {
        self.restore.stops.check(CANCELLED)?;
        self.open().await?;
        self.check_place().await?;
        if self.restore.request.tables_only {
            self.head.objects.retain(|object| object.belongs_to_table);
        }
        self.check_free().await
    }

    async fn create(&mut self, after_rows: bool) -> Result<()> {
        let Restore {
            connection, stops, ..
        } = &mut self.restore;
        let objects = self.head.objects.iter();
        for object in objects.filter(|object| object.after_rows == after_rows) {
            stops.check(CANCELLED)?;
            let parts = (
                object.label.as_str(),
                object.create.as_slice(),
                object.drop.as_deref(),
            );
            self.objects.create(&mut **connection, stops, parts).await?;
        }
        Ok(())
    }

    async fn line(&mut self) -> Result<ArchiveLine> {
        let stops = self.restore.stops;
        let lines = self.lines.as_mut().ok_or_else(damaged)?;
        tokio::select! {
            biased;
            () = stops.closed() => Err(connection_closing()),
            () = stops.cancellation.cancelled() => {
                Err(DriverError::new(ErrorKind::Cancelled, CANCELLED))
            }
            line = lines.recv() => line.ok_or_else(damaged)?.map_err(|_| damaged()),
        }
    }

    fn tables(&self) -> Vec<ArchivedObject> {
        let objects = self.head.objects.iter();
        objects.filter(|object| object.has_rows).cloned().collect()
    }

    async fn rows(&mut self, table: &ArchivedObject) -> Result<u64> {
        loop {
            match self.line().await? {
                ArchiveLine::Rows { sql, .. } => {
                    let Restore {
                        connection, stops, ..
                    } = &mut self.restore;
                    super::sql_file::execute(&mut **connection, &sql, stops)
                        .await
                        .map_err(|error| DriverError {
                            message: format!(
                                "Could not write to {}. {}",
                                table.label, error.message
                            ),
                            ..error
                        })?;
                }
                ArchiveLine::TableEnd { rows } => return Ok(rows),
                ArchiveLine::End { .. } => return Err(damaged()),
            }
        }
    }

    async fn copy(&mut self) -> Result<()> {
        for table in self.tables() {
            let count = self.rows(&table).await?;
            self.counts.push(count);
            let line = format!("{}: {count} rows", table.label);
            self.restore.output.line(line).await;
        }
        match self.line().await? {
            ArchiveLine::End { .. } => Ok(()),
            _ => Err(damaged()),
        }
    }

    async fn check(&mut self) -> Result<()> {
        for (table, sent) in self.tables().iter().zip(&self.counts) {
            let Some(count) = &table.count else {
                continue;
            };
            let row = first_row(self.restore.connection, count, self.restore.stops).await?;
            let stored = cell_text(row.first())?;
            if stored != sent.to_string() {
                return Err(refused(format!(
                    "The backup has {sent} rows of {}, but the database has {stored}.",
                    table.label
                )));
            }
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl CopySteps for Target<'_, '_> {
    fn stops(&self) -> &Stops {
        self.restore.stops
    }

    async fn work(&mut self, phase: MigrationPhase) -> Result<()> {
        match phase {
            MigrationPhase::Reading => self.read().await,
            MigrationPhase::Creating => {
                let (connection, stops) = (&mut *self.restore.connection, self.restore.stops);
                self.objects.begin(connection, stops).await?;
                self.create(false).await
            }
            MigrationPhase::Copying => self.copy().await,
            MigrationPhase::Checking => self.check().await,
            MigrationPhase::Linking => self.create(true).await,
            MigrationPhase::Committing => {
                self.restore.stops.check(CANCELLED)?;
                let (connection, stops) = (&mut *self.restore.connection, self.restore.stops);
                self.objects.commit(connection, stops).await
            }
            MigrationPhase::Undoing => {
                self.lines = None;
                let (connection, stops) = (&mut *self.restore.connection, self.restore.stops);
                self.objects.undo(connection, stops).await
            }
            _ => Ok(()),
        }
    }
}

pub(super) async fn run(restore: Restore<'_, '_>) -> Restored {
    let objects = NewObjects::new(restore.product.driver);
    let safety = objects.safety();
    let mut target = Target {
        restore,
        head: ArchiveHead::default(),
        lines: None,
        objects,
        counts: Vec::new(),
    };
    let ended = perform(safety, &mut target).await;
    let event = match ended.phase {
        MigrationPhase::Finished => BackupEvent::Done,
        MigrationPhase::Partial | MigrationPhase::Unknown => BackupEvent::Lost,
        _ => BackupEvent::Refused,
    };
    let lost = ended.lost();
    let undo = ended.undo_failure.as_ref();
    let leftover = match ended.phase {
        MigrationPhase::Partial => target
            .objects
            .explained_leftover(undo, ("objects", "the database")),
        _ => String::new(),
    };
    let outcome = ended.failure.map_or(Ok(()), |error| {
        Err(DriverError {
            message: format!("{}{leftover}", error.message),
            kind: if lost && !session_lost(&error) {
                ErrorKind::OutcomeUnknown
            } else {
                error.kind
            },
            ..error
        })
    });
    Restored { outcome, event }
}
