use crate::{
    Event,
    actor::{CatalogRead, Command, EventSink, Request, catalog_read},
    connection_machine::{CatalogSession as Catalog, ReadSession, read_session},
};
use choscordb_driver_api::*;
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) const CATALOG_RETRY: Duration = Duration::from_secs(30);
use tokio::sync::{mpsc, watch};

#[derive(Clone)]
pub(crate) struct SearchRoute {
    pub opener: Option<Arc<dyn SessionOpener>>,
    pub events: EventSink,
    pub shutdown: watch::Receiver<bool>,
    pub grace: Duration,
}

#[derive(Default)]
pub(crate) struct CatalogRoute {
    search: Mutex<Option<SearchRoute>>,
    reads: Mutex<Option<mpsc::Sender<CatalogRead>>>,
    in_transaction: AtomicBool,
}
impl CatalogRoute {
    pub(crate) fn reads(&self) -> Option<mpsc::Sender<CatalogRead>> {
        let reads = self
            .reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let catalog = if reads.is_some() {
            Catalog::Closed
        } else {
            Catalog::Unsupported
        };
        match read_session(self.in_transaction(), catalog) {
            ReadSession::Catalog => reads,
            ReadSession::Query => None,
        }
    }
    pub(crate) fn in_transaction(&self) -> bool {
        self.in_transaction.load(Ordering::Acquire)
    }
    pub(crate) fn follow(&self, state: Result<Option<bool>>) {
        let active = !matches!(state, Ok(Some(false)));
        self.in_transaction.store(active, Ordering::Release);
    }
    pub(crate) fn search_route(&self) -> Option<SearchRoute> {
        self.search
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    pub(crate) fn start(
        &self,
        connection: &dyn Connection,
        session: CatalogSession,
        capacity: usize,
    ) {
        *self.search.lock().unwrap_or_else(PoisonError::into_inner) = Some(SearchRoute {
            opener: connection.search_sessions(),
            events: session.events.clone(),
            shutdown: session.shutdown.clone(),
            grace: session.grace,
        });
        let mut current = self.reads.lock().unwrap_or_else(PoisonError::into_inner);
        *current = connection.sibling_sessions().map(|opener| {
            let (sender, reads) = mpsc::channel(capacity);
            tokio::spawn(run(opener, reads, session));
            sender
        });
    }
}

pub(crate) struct CatalogSession {
    pub id: ConnectionId,
    pub fallback: mpsc::WeakSender<Request>,
    pub events: EventSink,
    pub shutdown: watch::Receiver<bool>,
    pub grace: Duration,
}

async fn next_read(
    reads: &mut mpsc::Receiver<CatalogRead>,
    shutdown: &mut watch::Receiver<bool>,
) -> Option<CatalogRead> {
    tokio::select! {
        biased;
        _ = crate::operation::signalled(shutdown) => None,
        read = reads.recv() => read,
    }
}

async fn run(
    opener: Arc<dyn SessionOpener>,
    mut reads: mpsc::Receiver<CatalogRead>,
    mut task: CatalogSession,
) {
    let mut session: Option<Box<dyn Connection>> = None;
    let mut retry_at: Option<Instant> = None;
    let mut unanswered: Option<CatalogRead> = None;
    loop {
        let read = match unanswered.take() {
            Some(read) => read,
            None => match next_read(&mut reads, &mut task.shutdown).await {
                Some(read) => read,
                None => break,
            },
        };
        let catalog = match (&session, retry_at.is_some_and(|at| Instant::now() < at)) {
            (Some(_), _) => Catalog::Open,
            (None, true) => Catalog::RetryPending,
            (None, false) => Catalog::Closed,
        };
        let current = match (read_session(false, catalog), &mut session) {
            (ReadSession::Query, _) => None,
            (ReadSession::Catalog, Some(current)) => Some(current),
            (ReadSession::Catalog, None) => {
                let opened = tokio::select! {
                    biased;
                    _ = crate::operation::signalled(&mut task.shutdown) => break,
                    opened = opener.open() => opened,
                };
                match opened {
                    Ok(opened) => {
                        retry_at = None;
                        Some(session.insert(opened))
                    }
                    Err(error) => {
                        retry_at = Some(Instant::now() + CATALOG_RETRY);
                        task.events
                            .send(Event::OperationFailed {
                                connection: task.id,
                                error,
                            })
                            .await;
                        None
                    }
                }
            }
        };
        let current = match current {
            Some(current) => current,
            None => {
                if let Some(actor) = task.fallback.upgrade() {
                    let request = Request {
                        command: Command::Catalog(read),
                    };
                    if actor.send(request).await.is_err() {
                        break;
                    }
                }
                continue;
            }
        };
        let answer = catalog_read(&mut **current, task.id, &read, &mut task.shutdown).await;
        let lost = answer.error.as_ref().is_some_and(|error| {
            matches!(error.kind, ErrorKind::Disconnected | ErrorKind::Connection)
        });
        if lost && catalog == Catalog::Open {
            unanswered = Some(read);
        } else {
            answer.send(task.id, &task.events).await;
        }
        if lost && let Some(mut lost) = session.take() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the session is already lost; close only frees it"
            )]
            let _ = tokio::time::timeout(task.grace, lost.close()).await;
        }
    }
    if let Some(mut current) = session {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the catalog task ends; close only frees the session"
        )]
        let _ = tokio::time::timeout(task.grace, current.close()).await;
    }
}
