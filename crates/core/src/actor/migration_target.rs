use super::migration_session::{SavedSession, cell_text, check_no_transaction, first_row};
use super::migration_source::CANCELLED;
use super::*;
use crate::ExportId;
use crate::migration::SourceMessage;
use crate::migration::literal::{RowLiterals, add_literal, oracle_blob};
use crate::migration::plan::{MigrationPlan, PlannedTable, Product, plan_migration};
use crate::migration_machine::{MigrationEvent, MigrationPhase, MigrationSafety, step};
use crate::operation::{Stops, connection_closing, session_lost};
use std::collections::BTreeMap;
use tokio::sync::mpsc::Receiver;

const INSERT_ROWS: usize = 500;
const ORACLE_BLOCK_ROWS: usize = 100;
const INSERT_BYTES: usize = 1024 * 1024;
const UNDO_TIME: Duration = Duration::from_secs(120);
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

fn begin_transaction(driver: GridEditDriver) -> &'static [&'static str] {
    match driver {
        GridEditDriver::Postgres => &["BEGIN"],
        GridEditDriver::Sqlite => &["BEGIN IMMEDIATE", "PRAGMA defer_foreign_keys = ON"],
        GridEditDriver::Duckdb | GridEditDriver::SqlServer => &["BEGIN TRANSACTION"],
        GridEditDriver::Mysql | GridEditDriver::Oracle | GridEditDriver::ClickHouse => &[],
    }
}

fn safety(driver: GridEditDriver) -> MigrationSafety {
    if begin_transaction(driver).is_empty() {
        MigrationSafety::DropCreated
    } else {
        MigrationSafety::OneTransaction
    }
}

#[derive(Default)]
struct Batch {
    text: String,
    blobs: usize,
    declared: String,
    filled: String,
    rows: usize,
}

impl Batch {
    fn full(&self, driver: GridEditDriver) -> bool {
        let limit = if driver == GridEditDriver::Oracle {
            ORACLE_BLOCK_ROWS
        } else {
            INSERT_ROWS
        };
        self.rows >= limit || self.text.len() + self.filled.len() >= INSERT_BYTES
    }

    fn add(&mut self, row: RowLiterals, insert: &str, driver: GridEditDriver) {
        let values = row.values.join(", ");
        for blob in &row.blobs {
            self.blobs += 1;
            let (declared, filled) = oracle_blob(self.blobs, blob);
            self.declared.push_str(&declared);
            self.filled.push_str(&filled);
        }
        if driver == GridEditDriver::Oracle {
            self.text.push_str(&format!("{insert}({values}); "));
        } else {
            let separator = if self.rows == 0 { insert } else { ", " };
            self.text.push_str(&format!("{separator}({values})"));
        }
        self.rows += 1;
    }

    fn statement(&self, driver: GridEditDriver) -> String {
        if driver != GridEditDriver::Oracle {
            return self.text.clone();
        }
        let declare = if self.declared.is_empty() {
            String::new()
        } else {
            format!("DECLARE {} ", self.declared)
        };
        format!("{declare}BEGIN {} {}END;", self.filled, self.text)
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
    began: bool,
    created: usize,
    uncertain: Option<String>,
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
        check_no_transaction(self.connection, "target", self.stops).await?;
        self.check_character_set().await?;
        for index in 0..self.plan.tables.len() {
            self.check_free(index).await?;
        }
        let saved = SavedSession::prepare(self.connection, self.product, self.stops).await?;
        self.saved = Some(saved);
        Ok(())
    }

    async fn check_character_set(&mut self) -> Result<()> {
        if self.product.driver != GridEditDriver::Oracle {
            return Ok(());
        }
        let sql = "SELECT value FROM nls_database_parameters WHERE parameter = 'NLS_CHARACTERSET'";
        let row = first_row(self.connection, sql, self.stops).await?;
        let name = cell_text(row.first())?;
        if name.contains("UTF8") {
            Ok(())
        } else {
            Err(refused(format!(
                "The target Oracle database uses the character set {name}, which cannot store each character. Use a database with AL32UTF8."
            )))
        }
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
        for sql in begin_transaction(self.product.driver) {
            self.execute(sql).await?;
            self.began = true;
        }
        for index in 0..self.plan.tables.len() {
            self.stops.check(CANCELLED)?;
            let table = self.table(index)?;
            let (create, label) = (table.create.clone(), table.label.clone());
            let work = execute_ddl(self.connection, &create);
            match self.stops.until_closed(work).await {
                Ok(()) => self.created = index + 1,
                Err(error) => {
                    if session_lost(&error) {
                        self.uncertain = Some(label.clone());
                    }
                    return Err(DriverError {
                        message: format!("Could not create {label}. {}", error.message),
                        ..error
                    });
                }
            }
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
        if self.product.driver == GridEditDriver::ClickHouse {
            return Ok(());
        }
        self.stops.until_closed(self.connection.commit()).await
    }

    async fn undo(&mut self) -> Result<()> {
        let limit = if *self.stops.shutdown.borrow() {
            self.stops.grace
        } else {
            UNDO_TIME
        };
        let work = async {
            if safety(self.product.driver) == MigrationSafety::OneTransaction {
                return if self.began {
                    self.connection.rollback().await
                } else {
                    Ok(())
                };
            }
            if self.product.driver == GridEditDriver::Mysql {
                execute_ddl(self.connection, "SET SESSION foreign_key_checks = 0").await?;
            }
            let created: Vec<String> = self
                .plan
                .tables
                .iter()
                .take(self.created)
                .map(|table| table.drop.clone())
                .collect();
            for drop in created.iter().rev() {
                execute_ddl(self.connection, drop).await?;
                self.created -= 1;
            }
            Ok(())
        };
        tokio::time::timeout(limit, work).await.map_err(|_| {
            DriverError::new(
                ErrorKind::Disconnected,
                "The database did not remove the new tables in time.",
            )
        })?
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
                self.undo().await
            }
            _ => Ok(()),
        }
    }

    fn event_of(&self, phase: MigrationPhase, outcome: &Result<()>) -> MigrationEvent {
        let closing = *self.stops.shutdown.borrow();
        let interrupted = matches!(
            phase,
            MigrationPhase::Copying | MigrationPhase::Checking | MigrationPhase::Linking
        );
        match outcome {
            Ok(()) => MigrationEvent::Done,
            Err(_) if closing && interrupted => MigrationEvent::Stopped,
            Err(error) if session_lost(error) => MigrationEvent::Lost,
            Err(error) if error.kind == ErrorKind::Cancelled => MigrationEvent::Stopped,
            Err(_) => MigrationEvent::Refused,
        }
    }

    async fn perform(&mut self) -> (MigrationPhase, Option<DriverError>, Option<DriverError>) {
        let safety = safety(self.product.driver);
        let mut phase = MigrationPhase::Ready;
        let mut event = MigrationEvent::Start;
        let mut failure = None;
        let mut undo_failure = None;
        while let Some(next) = step(safety, phase, event) {
            phase = next;
            if phase.ended() {
                return (phase, failure, undo_failure);
            }
            let outcome = self.work(phase).await;
            event = self.event_of(phase, &outcome);
            match (phase, outcome) {
                (MigrationPhase::Undoing, Err(error)) => undo_failure = Some(error),
                (_, Err(error)) => failure = Some(error),
                _ => {}
            }
        }
        let stuck = DriverError::new(
            ErrorKind::Internal,
            format!("Could not continue the copy after {phase:?} and {event:?}."),
        );
        (MigrationPhase::Partial, Some(stuck), undo_failure)
    }

    fn left_tables(&self) -> String {
        let created = self.plan.tables.iter().take(self.created);
        let names = created.map(|table| table.label.as_str());
        let names: Vec<&str> = names.chain(self.uncertain.as_deref()).collect();
        names.join(", ")
    }

    fn explained(
        &self,
        phase: MigrationPhase,
        error: DriverError,
        undo: Option<&DriverError>,
    ) -> DriverError {
        let note = match phase {
            MigrationPhase::Partial => {
                let reason = undo.map_or(String::new(), |undo| {
                    format!(" Could not remove the new tables. {}", undo.message)
                });
                format!(
                    "{reason} Look for these tables in the target database and drop them: {}.",
                    self.left_tables()
                )
            }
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
        began: false,
        created: 0,
        uncertain: None,
        sent: Vec::new(),
        emptied: BTreeMap::new(),
        saved: None,
        reported: None,
    };
    let (phase, failure, undo_failure) = target.perform().await;
    target.messages = None;
    let restored = match target.saved.take() {
        Some(saved) => stops.until_closed(saved.restore(target.connection)).await,
        None => Ok(()),
    };
    let lost =
        failure.as_ref().is_some_and(session_lost) || undo_failure.is_some() || restored.is_err();
    let event = match failure {
        None => Event::MigrationFinished {
            run,
            tables: target.plan.tables.len() as u64,
            rows: target.sent.iter().sum(),
            notes: target.notes(),
        },
        Some(error) => Event::MigrationFailed {
            run,
            error: target.explained(phase, error, undo_failure.as_ref()),
        },
    };
    send(events, event).await;
    lost
}
