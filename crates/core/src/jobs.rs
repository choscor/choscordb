use crate::{ConnectionId, Event, ExportId, operation::connection_closing};
use choscordb_driver_api::{Arena, DriverError};
use choscordb_export::Cancellation;
use std::collections::HashMap;

type Failure = Box<dyn FnOnce(ExportId, DriverError) -> Event + Send>;

struct Job {
    connection: ConnectionId,
    cancellation: Cancellation,
    failure: Failure,
}

#[derive(Default)]
pub(crate) struct Jobs {
    running: Arena<Job>,
    owners: HashMap<ConnectionId, ExportId>,
    lenders: HashMap<ConnectionId, ExportId>,
    delayed: Option<Event>,
}

impl Jobs {
    pub(crate) fn is_busy(&self, connection: ConnectionId) -> bool {
        self.owners.contains_key(&connection) || self.lenders.contains_key(&connection)
    }
    pub(crate) fn start(
        &mut self,
        connection: ConnectionId,
        failure: impl FnOnce(ExportId, DriverError) -> Event + Send + 'static,
    ) -> (ExportId, Cancellation) {
        let cancellation = Cancellation::default();
        let id = self.running.insert(Job {
            connection,
            cancellation: cancellation.clone(),
            failure: Box::new(failure),
        });
        self.owners.insert(connection, id);
        (id, cancellation)
    }
    pub(crate) fn lend(&mut self, connection: ConnectionId, job: ExportId) {
        self.lenders.insert(connection, job);
    }
    pub(crate) fn cancellation(&self, job: ExportId) -> Option<&Cancellation> {
        self.running.get(job).map(|job| &job.cancellation)
    }
    pub(crate) fn take_delayed(&mut self) -> Option<Event> {
        self.delayed.take()
    }
    pub(crate) fn observe(&mut self, event: &Event) {
        if let Event::ExportFinished { export: id, .. }
        | Event::ExportFailed { export: id, .. }
        | Event::TableExportFinished { export: id, .. }
        | Event::TableExportFailed { export: id, .. }
        | Event::TableImportFinished { import: id, .. }
        | Event::TableImportFailed { import: id, .. }
        | Event::SqlFileFinished { run: id, .. }
        | Event::SqlFileFailed { run: id, .. }
        | Event::MigrationFinished { run: id, .. }
        | Event::MigrationFailed { run: id, .. }
        | Event::BackupFinished { run: id, .. }
        | Event::BackupFailed { run: id, .. } = event
            && let Some(job) = self.running.remove(*id)
        {
            self.owners.remove(&job.connection);
            self.lenders.retain(|_, lent| lent != id);
        }
    }
    pub(crate) fn end_before(&mut self, connection: ConnectionId, event: Event) -> Event {
        self.lenders.remove(&connection);
        let unfinished = self
            .owners
            .remove(&connection)
            .and_then(|id| Some((id, self.running.remove(id)?)));
        let Some((id, job)) = unfinished else {
            return event;
        };
        self.lenders.retain(|_, lent| *lent != id);
        job.cancellation.cancel();
        self.delayed = Some(event);
        (job.failure)(id, connection_closing())
    }
}
