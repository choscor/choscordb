use super::*;
use crate::migration_machine::{MigrationEvent, MigrationPhase, MigrationSafety, step};
use crate::operation::{Stops, session_lost};

const UNDO_TIME: Duration = Duration::from_secs(120);

pub(super) async fn ask_store(
    connection: &mut dyn Connection,
    step: &str,
    stops: &Stops,
) -> Result<Option<String>> {
    let handle = connection.cancellation_handle();
    stops
        .interruptible(handle, connection.backup_step(step))
        .await
}

fn begin_transaction(sql: Option<GridEditDriver>) -> &'static [&'static str] {
    let Some(driver) = sql else {
        return &[];
    };
    match driver {
        GridEditDriver::Postgres => &["BEGIN"],
        GridEditDriver::Sqlite => &["BEGIN IMMEDIATE", "PRAGMA defer_foreign_keys = ON"],
        GridEditDriver::Duckdb | GridEditDriver::SqlServer => &["BEGIN TRANSACTION"],
        GridEditDriver::Mysql | GridEditDriver::Oracle | GridEditDriver::ClickHouse => &[],
    }
}

pub(super) struct NewObjects {
    sql: Option<GridEditDriver>,
    began: bool,
    created: Vec<(String, String)>,
    uncertain: Option<String>,
}

impl NewObjects {
    pub(super) fn new(sql: Option<GridEditDriver>) -> Self {
        Self {
            sql,
            began: false,
            created: Vec::new(),
            uncertain: None,
        }
    }

    pub(super) fn safety(&self) -> MigrationSafety {
        if begin_transaction(self.sql).is_empty() {
            MigrationSafety::DropCreated
        } else {
            MigrationSafety::OneTransaction
        }
    }

    pub(super) async fn begin(
        &mut self,
        connection: &mut dyn Connection,
        stops: &Stops,
    ) -> Result<()> {
        for sql in begin_transaction(self.sql) {
            super::sql_file::execute(connection, sql, stops).await?;
            self.began = true;
        }
        Ok(())
    }

    pub(super) async fn run(&self, connection: &mut dyn Connection, step: &str) -> Result<()> {
        match self.sql {
            Some(_) => execute_ddl(connection, step).await,
            None => connection.backup_step(step).await.map(drop),
        }
    }

    pub(super) async fn create(
        &mut self,
        connection: &mut dyn Connection,
        stops: &Stops,
        (label, statements, drop): (&str, &[String], Option<&str>),
    ) -> Result<()> {
        for (index, sql) in statements.iter().enumerate() {
            let created = stops.until_closed(self.run(connection, sql)).await;
            match (created, drop) {
                (Ok(()), Some(drop)) if index == 0 => {
                    self.created.push((label.to_owned(), drop.to_owned()));
                }
                (Ok(()), _) => {}
                (Err(error), _) => {
                    if session_lost(&error) && index == 0 && drop.is_some() {
                        self.uncertain = Some(label.to_owned());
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

    pub(super) async fn commit(
        &self,
        connection: &mut dyn Connection,
        stops: &Stops,
    ) -> Result<()> {
        match self.sql {
            Some(GridEditDriver::ClickHouse) => Ok(()),
            Some(_) => stops.until_closed(connection.commit()).await,
            None => stops.until_closed(connection.keep_restored()).await,
        }
    }

    async fn remove(&mut self, connection: &mut dyn Connection) -> Result<()> {
        if self.safety() == MigrationSafety::OneTransaction {
            return if self.began {
                connection.rollback().await
            } else {
                Ok(())
            };
        }
        if self.sql == Some(GridEditDriver::Mysql) {
            execute_ddl(connection, "SET SESSION foreign_key_checks = 0").await?;
        }
        while let Some((_, drop)) = self.created.last() {
            self.run(connection, drop).await?;
            self.created.pop();
        }
        Ok(())
    }

    pub(super) async fn undo(
        &mut self,
        connection: &mut dyn Connection,
        stops: &Stops,
    ) -> Result<()> {
        let limit = if *stops.shutdown.borrow() {
            stops.grace
        } else {
            UNDO_TIME
        };
        tokio::time::timeout(limit, self.remove(connection))
            .await
            .map_err(|_| {
                DriverError::new(
                    ErrorKind::Disconnected,
                    "The database did not remove the new objects in time.",
                )
            })?
    }

    fn left(&self) -> String {
        let created = self.created.iter().map(|(label, _)| label.as_str());
        let names: Vec<&str> = created.chain(self.uncertain.as_deref()).collect();
        names.join(", ")
    }

    pub(super) fn explained_leftover(
        &self,
        undo: Option<&DriverError>,
        (objects, place): (&str, &str),
    ) -> String {
        let reason = undo.map_or(String::new(), |undo| {
            format!(" Could not remove the new {objects}. {}", undo.message)
        });
        format!(
            "{reason} Look for these {objects} in {place} and drop them: {}.",
            self.left()
        )
    }
}

pub(super) fn copy_failure(
    ended: &Ended,
    error: DriverError,
    (objects, names): (&NewObjects, &str),
) -> DriverError {
    let note = match ended.phase {
        MigrationPhase::Partial => {
            objects.explained_leftover(ended.undo_failure.as_ref(), (names, "the target database"))
        }
        MigrationPhase::Unknown => {
            format!(" The target database has all of the new {names} or none of them.")
        }
        _ => " The target database did not change.".to_owned(),
    };
    let kind = match (ended.phase, error.kind) {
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

#[async_trait::async_trait]
pub(super) trait CopySteps: Send {
    fn stops(&self) -> &Stops;
    async fn work(&mut self, phase: MigrationPhase) -> Result<()>;
}

pub(super) struct Ended {
    pub(super) phase: MigrationPhase,
    pub(super) failure: Option<DriverError>,
    pub(super) undo_failure: Option<DriverError>,
}

impl Ended {
    pub(super) fn lost(&self) -> bool {
        self.failure.as_ref().is_some_and(session_lost) || self.undo_failure.is_some()
    }
}

fn event_of(stops: &Stops, phase: MigrationPhase, outcome: &Result<()>) -> MigrationEvent {
    let closing = *stops.shutdown.borrow();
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

pub(super) async fn perform(safety: MigrationSafety, steps: &mut dyn CopySteps) -> Ended {
    let mut phase = MigrationPhase::Ready;
    let mut event = MigrationEvent::Start;
    let mut failure = None;
    let mut undo_failure = None;
    while let Some(next) = step(safety, phase, event) {
        phase = next;
        if phase.ended() {
            return Ended {
                phase,
                failure,
                undo_failure,
            };
        }
        let outcome = steps.work(phase).await;
        event = event_of(steps.stops(), phase, &outcome);
        match (phase, outcome) {
            (MigrationPhase::Undoing, Err(error)) => undo_failure = Some(error),
            (_, Err(error)) => failure = Some(error),
            _ => {}
        }
    }
    Ended {
        phase: MigrationPhase::Partial,
        failure: Some(DriverError::new(
            ErrorKind::Internal,
            format!("Could not continue after {phase:?} and {event:?}."),
        )),
        undo_failure,
    }
}
