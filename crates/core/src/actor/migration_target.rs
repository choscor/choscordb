use super::insert_batch::Batch;
use super::migration_session::{
    SavedSession, cell_text, check_character_set, check_no_transaction, first_row,
};
use super::migration_source::CANCELLED;
use super::new_objects::{CopySteps, NewObjects, perform};
use super::*;
use crate::ExportId;
use crate::migration::SourceMessage;
use crate::migration::literal::{RowLiterals, add_literal};
use crate::migration::plan::{MigrationPlan, PlannedTable, Product, plan_migration};
use crate::migration_machine::MigrationPhase;
use crate::operation::{Stops, connection_closing, session_lost};
use std::collections::BTreeMap;
use tokio::sync::mpsc::Receiver;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

pub(super) type SourceReceiver = Receiver<Result<SourceMessage>>;

fn refused(message: impl Into<String>) -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, message)
}

fn source_stopped() -> DriverError {
    DriverError::new(
        ErrorKind::Io,
        "The source connection stopped before it sent all rows.",
    )
}

fn from_source(error: DriverError) -> DriverError {
    let kind = if session_lost(&error) {
        ErrorKind::Io
    } else {
        error.kind
    };
    DriverError {
        message: format!("Could not read the source. {}", error.message),
        kind,
        ..error
    }
}

struct Target<'a> {
    connection: &'a mut dyn Connection,
    run: ExportId,
    source: Product,
    product: Product,
    stops: &'a Stops,
    events: &'a EventSink,
    messages: Option<SourceReceiver>,
    plan: MigrationPlan,
    objects: NewObjects,
    sent: Vec<u64>,
    emptied: BTreeMap<String, u64>,
    saved: Option<SavedSession>,
    reported: Option<tokio::time::Instant>,
}

impl Target<'_> {
    async fn message(&mut self) -> Result<SourceMessage> {
        let messages = self.messages.as_mut().ok_or_else(source_stopped)?;
        tokio::select! {
            biased;
            () = self.stops.closed() => Err(connection_closing()),
            () = self.stops.cancellation.cancelled() => {
                Err(DriverError::new(ErrorKind::Cancelled, CANCELLED))
            }
            message = messages.recv() => {
                message.ok_or_else(source_stopped)?.map_err(from_source)
            }
        }
    }

    async fn execute(&mut self, sql: &str) -> Result<()> {
        super::sql_file::execute(self.connection, sql, self.stops).await
    }

    async fn read(&mut self) -> Result<()> {
        self.stops.check(CANCELLED)?;
        let SourceMessage::Tables(tables) = self.message().await? else {
            return Err(source_stopped());
        };
        self.plan = plan_migration(self.source, self.product, &tables)?;
        self.sent = vec![0; self.plan.tables.len()];
        check_no_transaction(
            self.connection,
            ("target connection", "copy tables"),
            self.stops,
        )
        .await?;
        check_character_set(self.connection, self.product.driver, self.stops).await?;
        for index in 0..self.plan.tables.len() {
            self.check_free(index).await?;
        }
        let saved = SavedSession::prepare(self.connection, self.product, self.stops).await?;
        self.saved = Some(saved);
        Ok(())
    }

    async fn check_free(&mut self, index: usize) -> Result<()> {
        let table = self.table(index)?;
        let (label, sql) = (
            table.name.clone(),
            format!("SELECT 1 FROM {} WHERE 1 = 0", table.name),
        );
        match self.execute(&sql).await {
            Ok(()) => Err(refused(format!(
                "The target database already has {label}. Rename or drop it, or remove the table from the copy."
            ))),
            Err(error) if session_lost(&error) || error.kind == ErrorKind::Cancelled => Err(error),
            Err(_) => Ok(()),
        }
    }

    fn table(&self, index: usize) -> Result<&PlannedTable> {
        self.plan
            .tables
            .get(index)
            .ok_or_else(|| DriverError::new(ErrorKind::Internal, "The copy plan has no table."))
    }

    async fn create(&mut self) -> Result<()> {
        self.objects.begin(self.connection, self.stops).await?;
        for index in 0..self.plan.tables.len() {
            self.stops.check(CANCELLED)?;
            let table = self.table(index)?.clone();
            let create = [table.create];
            let object = (table.label.as_str(), &create[..], Some(table.drop.as_str()));
            self.objects
                .create(self.connection, self.stops, object)
                .await?;
        }
        Ok(())
    }

    async fn copy(&mut self) -> Result<()> {
        for index in 0..self.plan.tables.len() {
            self.copy_table(index).await?;
        }
        match self.message().await? {
            SourceMessage::End => Ok(()),
            _ => Err(source_stopped()),
        }
    }

    async fn copy_table(&mut self, index: usize) -> Result<()> {
        let table = self.table(index)?.clone();
        let mut batch = Batch::default();
        let mut received = 0;
        loop {
            match self.message().await? {
                SourceMessage::Rows(rows) => {
                    for row in rows {
                        received += 1;
                        self.add(&mut batch, &table, &row, received)?;
                        if batch.full(self.product.driver) {
                            self.write(&mut batch, &table, index).await?;
                        }
                    }
                }
                SourceMessage::TableEnd(count) if count == received => {
                    self.write(&mut batch, &table, index).await?;
                    return Ok(());
                }
                _ => return Err(source_stopped()),
            }
        }
    }

    fn add(
        &mut self,
        batch: &mut Batch,
        table: &PlannedTable,
        row: &Row,
        number: u64,
    ) -> Result<()> {
        if row.len() != table.columns.len() {
            return Err(source_stopped());
        }
        let mut literals = RowLiterals {
            earlier_blobs: batch.blobs,
            ..Default::default()
        };
        for (value, column) in row.iter().zip(&table.columns) {
            literals.empty_as_null = false;
            add_literal(&mut literals, value, column, self.product.driver).map_err(|reason| {
                refused(format!(
                    "Could not copy row {number} of {}, column {}. {reason}",
                    table.label, column.name
                ))
            })?;
            if literals.empty_as_null {
                let place = format!("{}.{}", table.label, column.name);
                *self.emptied.entry(place).or_default() += 1;
            }
        }
        batch.add(literals, &table.insert, self.product.driver);
        Ok(())
    }

    async fn write(&mut self, batch: &mut Batch, table: &PlannedTable, index: usize) -> Result<()> {
        let batch = std::mem::take(batch);
        if batch.rows > 0 {
            let sql = batch.statement(self.product.driver);
            self.execute(&sql).await.map_err(|error| DriverError {
                message: format!("Could not write to {}. {}", table.label, error.message),
                ..error
            })?;
            if let Some(sent) = self.sent.get_mut(index) {
                *sent += batch.rows as u64;
            }
        }
        self.report(&table.label, index).await;
        Ok(())
    }

    async fn report(&mut self, table: &str, index: usize) {
        let recent = |at: tokio::time::Instant| at.elapsed() < PROGRESS_INTERVAL;
        if self.reported.is_some_and(recent) {
            return;
        }
        self.reported = Some(tokio::time::Instant::now());
        let event = Event::MigrationProgress {
            run: self.run,
            table: table.to_owned(),
            completed: index as u64,
            total: self.plan.tables.len() as u64,
            rows: self.sent.iter().sum(),
        };
        send(self.events, event).await;
    }

    async fn check(&mut self) -> Result<()> {
        for index in 0..self.plan.tables.len() {
            let table = self.table(index)?;
            let (sql, label) = (table.count.clone(), table.label.clone());
            let row = first_row(self.connection, &sql, self.stops).await?;
            let stored = cell_text(row.first())?;
            let sent = self.sent.get(index).copied().unwrap_or_default();
            if stored != sent.to_string() {
                return Err(refused(format!(
                    "The source sent {sent} rows of {label}, but the target has {stored}."
                )));
            }
        }
        Ok(())
    }

    async fn link(&mut self) -> Result<()> {
        for index in 0..self.plan.tables.len() {
            let table = self.table(index)?;
            let (links, label) = (table.links.clone(), table.label.clone());
            for link in links {
                self.execute(&link).await.map_err(|error| DriverError {
                    message: format!("Could not add a foreign key to {label}. {}", error.message),
                    ..error
                })?;
            }
        }
        Ok(())
    }

    async fn commit(&mut self) -> Result<()> {
        self.stops.check(CANCELLED)?;
        self.objects.commit(self.connection, self.stops).await
    }

    fn explained(
        &self,
        phase: MigrationPhase,
        error: DriverError,
        undo: Option<&DriverError>,
    ) -> DriverError {
        let note = match phase {
            MigrationPhase::Partial => self
                .objects
                .explained_leftover(undo, ("tables", "the target database")),
            MigrationPhase::Unknown => {
                " The target database has all of the new tables or none of them.".to_owned()
            }
            _ => " The target database did not change.".to_owned(),
        };
        let kind = match (phase, error.kind) {
            (MigrationPhase::Partial, ErrorKind::Cancelled) => ErrorKind::Query,
            (MigrationPhase::Unknown, _) => ErrorKind::OutcomeUnknown,
            (_, kind) => kind,
        };
        DriverError {
            message: format!("{}{note}", error.message),
            kind,
            ..error
        }
    }

    fn notes(&self) -> Vec<String> {
        let emptied = self
            .emptied
            .iter()
            .map(|(place, count)| format!("{place}: Oracle stored {count} empty values as NULL."));
        self.plan.notes.iter().cloned().chain(emptied).collect()
    }
}

#[async_trait::async_trait]
impl CopySteps for Target<'_> {
    fn stops(&self) -> &Stops {
        self.stops
    }

    async fn work(&mut self, phase: MigrationPhase) -> Result<()> {
        match phase {
            MigrationPhase::Reading => self.read().await,
            MigrationPhase::Creating => self.create().await,
            MigrationPhase::Copying => self.copy().await,
            MigrationPhase::Checking => self.check().await,
            MigrationPhase::Linking => self.link().await,
            MigrationPhase::Committing => self.commit().await,
            MigrationPhase::Undoing => {
                self.messages = None;
                self.objects.undo(self.connection, self.stops).await
            }
            _ => Ok(()),
        }
    }
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    run: ExportId,
    (source, product): (Product, Product),
    messages: SourceReceiver,
    stops: &Stops,
    events: &EventSink,
) -> bool {
    let mut target = Target {
        connection,
        run,
        source,
        product,
        stops,
        events,
        messages: Some(messages),
        plan: MigrationPlan::default(),
        objects: NewObjects::new(product.driver),
        sent: Vec::new(),
        emptied: BTreeMap::new(),
        saved: None,
        reported: None,
    };
    let safety = target.objects.safety();
    let ended = perform(safety, &mut target).await;
    target.messages = None;
    let restored = match target.saved.take() {
        Some(saved) => stops.until_closed(saved.restore(target.connection)).await,
        None => Ok(()),
    };
    let lost = ended.lost() || restored.is_err();
    let event = match ended.failure {
        None => Event::MigrationFinished {
            run,
            tables: target.plan.tables.len() as u64,
            rows: target.sent.iter().sum(),
            notes: target.notes(),
        },
        Some(error) => Event::MigrationFailed {
            run,
            error: target.explained(ended.phase, error, ended.undo_failure.as_ref()),
        },
    };
    send(events, event).await;
    lost
}
