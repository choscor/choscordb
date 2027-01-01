use crate::{ConnectionId, DataSearchUpdate, Event, ExportId};
use choscordb_driver_api::{Arena, DriverError};
use choscordb_export::Cancellation;
use std::collections::{HashMap, VecDeque};

type Updates = Box<dyn FnMut() -> DataSearchUpdate + Send>;
type Failure = Box<dyn FnOnce(ExportId, DriverError) -> Event + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Lane {
    Session,
    Search,
}

struct Job {
    owner: (ConnectionId, Lane),
    cancellation: Cancellation,
    failure: Failure,
    updates: Option<Updates>,
}

#[derive(Default)]
pub(crate) struct Jobs {
    running: Arena<Job>,
    owners: HashMap<(ConnectionId, Lane), ExportId>,
    lenders: HashMap<ConnectionId, ExportId>,
    delayed: VecDeque<Event>,
}

impl Jobs {
    pub(crate) fn is_busy(&self, connection: ConnectionId, lane: Lane) -> bool {
        self.owners.contains_key(&(connection, lane))
            || lane == Lane::Session && self.lenders.contains_key(&connection)
    }
    pub(crate) fn start(
        &mut self,
        owner: (ConnectionId, Lane),
        failure: impl FnOnce(ExportId, DriverError) -> Event + Send + 'static,
    ) -> (ExportId, Cancellation) {
        let cancellation = Cancellation::default();
        let id = self.running.insert(Job {
            owner,
            cancellation: cancellation.clone(),
            failure: Box::new(failure),
            updates: None,
        });
        self.owners.insert(owner, id);
        (id, cancellation)
    }
    pub(crate) fn lend(&mut self, connection: ConnectionId, job: ExportId) {
        self.lenders.insert(connection, job);
    }
    pub(crate) fn follow(
        &mut self,
        job: ExportId,
        updates: impl FnMut() -> DataSearchUpdate + Send + 'static,
    ) {
        if let Some(job) = self.running.get_mut(job) {
            job.updates = Some(Box::new(updates));
        }
    }
    pub(crate) fn cancellation(&self, job: ExportId) -> Option<&Cancellation> {
        self.running.get(job).map(|job| &job.cancellation)
    }
    pub(crate) fn delay(&mut self, event: Event) {
        self.delayed.push_back(event);
    }
    pub(crate) fn take_delayed(&mut self) -> Option<Event> {
        self.delayed.pop_front()
    }
    pub(crate) fn observe(&mut self, mut event: Event) -> Option<Event> {
        let ended = match &mut event {
            Event::ExportFinished { export: id, .. }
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
            | Event::BackupFailed { run: id, .. } => *id,
            Event::DataSearch { search, update } => {
                let updates = self.running.get_mut(*search)?.updates.as_mut()?;
                **update = updates();
                if !update.status.phase.is_ended() {
                    return Some(event);
                }
                *search
            }
            _ => return Some(event),
        };
        if let Some(job) = self.running.remove(ended) {
            self.owners.remove(&job.owner);
            self.lenders.retain(|_, lent| *lent != ended);
        }
        Some(event)
    }
    pub(crate) fn end_before(
        &mut self,
        connection: ConnectionId,
        lanes: &[Lane],
        reason: &DriverError,
        event: Event,
    ) -> Event {
        if lanes.contains(&Lane::Session) {
            self.lenders.remove(&connection);
        }
        for lane in lanes {
            let unfinished = self
                .owners
                .remove(&(connection, *lane))
                .and_then(|id| Some((id, self.running.remove(id)?)));
            if let Some((id, job)) = unfinished {
                self.lenders.retain(|_, lent| *lent != id);
                self.delayed.push_back((job.failure)(id, reason.clone()));
                job.cancellation.cancel();
            }
        }
        match self.delayed.pop_front() {
            Some(first) => {
                self.delayed.push_back(event);
                first
            }
            None => event,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::ErrorKind;

    #[test]
    fn a_job_learns_why_it_ended_before_it_is_told_to_stop() {
        let mut arena = Arena::default();
        let connection = arena.insert(());
        for lane in [Lane::Session, Lane::Search] {
            let mut jobs = Jobs::default();
            let (told, seen) = std::sync::mpsc::channel::<Cancellation>();
            let (id, cancellation) = jobs.start((connection, lane), move |export, error| {
                assert!(!seen.recv().unwrap().is_cancelled());
                Event::ExportFailed {
                    export,
                    query: export,
                    error,
                }
            });
            told.send(cancellation.clone()).unwrap();
            let reason = DriverError::new(ErrorKind::Disconnected, "The connection moved.");
            let closed = Event::Disconnected { connection };
            let first = jobs.end_before(connection, &[lane], &reason, closed);
            assert!(matches!(
                first,
                Event::ExportFailed { export, error, .. }
                    if export == id && error.message == reason.message
            ));
            assert!(cancellation.is_cancelled());
        }
    }
}
