use super::backup::Output;
use super::migration_session::{
    cell_text, check_character_set, check_no_transaction, find_row, first_row,
};
use super::migration_target::{SourceReceiver, from_source, source_stopped};
use super::new_objects::{CopySteps, NewObjects, ask_store, perform};
use super::*;
use crate::backup::ScriptProduct;
use crate::backup_archive::{
    ArchiveHead, ArchiveLine, ArchiveReader, Archived, ArchivedObject, check_archive,
};
use crate::backup_machine::BackupEvent;
use crate::migration::SourceMessage;
use crate::migration_machine::MigrationPhase;
use crate::operation::{Stops, connection_closing, session_lost};
use std::path::PathBuf;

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

pub(super) enum Origin<'a> {
    File(&'a ScriptRestore),
    Copy(Option<SourceReceiver>),
}

#[async_trait::async_trait]
pub(super) trait Report: Send {
    async fn records(&mut self, _label: &str, _tables: (u64, u64), _records: u64) {}
    async fn table(&mut self, _label: &str, _records: u64) {}
}

#[async_trait::async_trait]
impl Report for Output<'_> {
    async fn table(&mut self, label: &str, records: u64) {
        self.line(format!("{label}: {}", counted(records as usize, "row")))
            .await;
    }
}

pub(super) struct Restore<'a> {
    pub(super) connection: &'a mut dyn Connection,
    pub(super) product: ScriptProduct,
    pub(super) origin: Origin<'a>,
    pub(super) stops: &'a Stops,
    pub(super) report: &'a mut dyn Report,
}

pub(super) struct Target<'a> {
    restore: Restore<'a>,
    head: ArchiveHead,
    lines: Option<SourceReceiver>,
    pub(super) objects: NewObjects,
    pub(super) counts: Vec<u64>,
}

pub(super) struct Restored {
    pub(super) outcome: Result<()>,
    pub(super) event: BackupEvent,
}

fn send_lines(mut reader: ArchiveReader, sender: &mpsc::Sender<Result<SourceMessage>>) {
    loop {
        let line = reader.next_line();
        let last = matches!(line, Err(_) | Ok(ArchiveLine::End { .. }));
        let message = match line {
            Ok(ArchiveLine::Rows { sql, rows }) => Ok(SourceMessage::Steps(sql, rows)),
            Ok(ArchiveLine::TableEnd { rows }) => Ok(SourceMessage::TableEnd(rows)),
            Ok(ArchiveLine::End { .. }) => Ok(SourceMessage::End),
            Err(_) => Err(damaged()),
        };
        if sender.blocking_send(message).is_err() || last {
            return;
        }
    }
}

impl<'a> Target<'a> {
    pub(super) fn new(restore: Restore<'a>) -> Self {
        Self {
            objects: NewObjects::new(restore.product.sql),
            restore,
            head: ArchiveHead::default(),
            lines: None,
            counts: Vec::new(),
        }
    }

    async fn open(&mut self) -> Result<()> {
        let file = match &mut self.restore.origin {
            Origin::File(request) => &request.file,
            Origin::Copy(messages) => {
                self.lines = messages.take();
                return match self.message().await? {
                    SourceMessage::Head(head) => {
                        self.head = head;
                        Ok(())
                    }
                    _ => Err(source_stopped()),
                };
            }
        };
        let path = file.clone();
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
        let from = crate::BackupFamily::from_driver(&self.head.product);
        let own = crate::BackupFamily::from_driver(product.id);
        let readable = own
            .zip(from)
            .is_some_and(|(own, from)| own.reads_backup_of(from));
        if !readable {
            return Err(refused(format!(
                "This backup is from {}. Choose a connection of the same product.",
                from.map_or(self.head.product.as_str(), |family| family.client())
            )));
        }
        check_no_transaction(&mut **connection, ("connection", "restore a backup"), stops).await?;
        let Some(driver) = product.sql else {
            return Ok(());
        };
        check_character_set(&mut **connection, driver, stops).await?;
        let row = first_row(&mut **connection, scope_query(driver), stops).await?;
        let scope = cell_text(row.first())?;
        if self.head.names_scope && scope != self.head.scope {
            let place = if driver == GridEditDriver::Oracle {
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
            let (connection, stops) = (&mut *self.restore.connection, self.restore.stops);
            let found = match self.restore.product.sql {
                Some(_) => find_row(connection, taken, stops).await?.is_some(),
                None => ask_store(connection, taken, stops).await?.is_some(),
            };
            if found {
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
        if matches!(self.restore.origin, Origin::File(request) if request.tables_only) {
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

    async fn message(&mut self) -> Result<SourceMessage> {
        let stops = self.restore.stops;
        let copies = matches!(self.restore.origin, Origin::Copy(_));
        let (stopped, cancelled) = if copies {
            (source_stopped(), super::migration_source::CANCELLED)
        } else {
            (damaged(), CANCELLED)
        };
        let Some(lines) = self.lines.as_mut() else {
            return Err(stopped);
        };
        tokio::select! {
            biased;
            () = stops.closed() => Err(connection_closing()),
            () = stops.cancellation.cancelled() => {
                Err(DriverError::new(ErrorKind::Cancelled, cancelled))
            }
            message = lines.recv() => match message {
                Some(Err(error)) if copies => Err(from_source(error)),
                Some(message) => message,
                None => Err(stopped),
            },
        }
    }

    async fn execute(&mut self, label: &str, step: &str) -> Result<()> {
        let Restore {
            connection,
            stops,
            product,
            ..
        } = &mut self.restore;
        let written = match product.sql {
            Some(_) => super::sql_file::execute(&mut **connection, step, stops).await,
            None => {
                let write = connection.backup_step(step);
                stops.until_closed(write).await.map(drop)
            }
        };
        written.map_err(|error| DriverError {
            message: format!("Could not write to {label}. {}", error.message),
            ..error
        })
    }

    fn tables(&self) -> Vec<ArchivedObject> {
        let objects = self.head.objects.iter();
        objects.filter(|object| object.has_rows).cloned().collect()
    }

    async fn rows(&mut self, table: &ArchivedObject, tables: (u64, u64)) -> Result<u64> {
        let mut received = 0;
        loop {
            match self.message().await? {
                SourceMessage::Steps(step, records) => {
                    self.execute(&table.label, &step).await?;
                    received += records;
                    let report = &mut self.restore.report;
                    report.records(&table.label, tables, records).await;
                }
                SourceMessage::TableEnd(records) if records == received => return Ok(records),
                _ => return Err(damaged()),
            }
        }
    }

    async fn copy(&mut self) -> Result<()> {
        let tables = self.tables();
        for (index, table) in (0..).zip(&tables) {
            let count = self.rows(table, (index, tables.len() as u64)).await?;
            self.counts.push(count);
            self.restore.report.table(&table.label, count).await;
        }
        match self.message().await? {
            SourceMessage::End => Ok(()),
            _ => Err(damaged()),
        }
    }

    async fn stored(&mut self, count: &str) -> Result<Option<String>> {
        let Restore {
            connection,
            stops,
            product,
            ..
        } = &mut self.restore;
        if product.sql.is_none() {
            return ask_store(&mut **connection, count, stops).await;
        }
        let row = first_row(&mut **connection, count, stops).await?;
        cell_text(row.first()).map(Some)
    }

    async fn check(&mut self) -> Result<()> {
        for (table, sent) in self.tables().iter().zip(self.counts.clone()) {
            let Some(count) = &table.count else {
                continue;
            };
            let Some(stored) = self.stored(count).await? else {
                continue;
            };
            if stored != sent.to_string() {
                return Err(refused(format!(
                    "The source has {sent} rows of {}, but the database has {stored}.",
                    table.label
                )));
            }
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl CopySteps for Target<'_> {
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

pub(super) async fn run(restore: Restore<'_>) -> Restored {
    let mut target = Target::new(restore);
    let ended = perform(target.objects.safety(), &mut target).await;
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
