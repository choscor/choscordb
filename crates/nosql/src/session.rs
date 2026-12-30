use crate::{
    error::{cancelled, closed, lost, timed_out, worker_failed},
    session_machine::{SessionEvent, SessionMode, SessionPhase, step},
    store::{Server, Store},
};
use choscordb_driver_api::{CancelSignal, DriverError, Result, ResultSpool};
use std::{pin::Pin, sync::Arc, time::Duration};
use tokio::{sync::oneshot, time::Instant};

const STOP_WAIT: Duration = Duration::from_secs(5);

pub(crate) type Work<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
pub(crate) type Job<S, T> = Box<dyn for<'a> FnOnce(&'a mut S) -> Work<'a, T> + Send>;

#[derive(Clone)]
pub(crate) struct Guard {
    pub(crate) cancel: Arc<CancelSignal>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) results: Option<Arc<ResultSpool>>,
}

impl Guard {
    pub(crate) fn cancelled_by(cancel: Arc<CancelSignal>) -> Self {
        Self {
            cancel,
            deadline: None,
            results: None,
        }
    }
    pub(crate) fn within(duration: Duration) -> Self {
        Self {
            deadline: Some(Instant::now() + duration),
            ..Self::cancelled_by(CancelSignal::new())
        }
    }
}

struct Slot<S: Server> {
    server: Arc<S>,
    store: Option<S::Store>,
    mode: SessionMode,
    phase: SessionPhase,
}

async fn expired(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

fn label<S: Server>() -> &'static str {
    S::ENGINE.traits().label
}

impl<S: Server> Slot<S> {
    fn fire(&mut self, event: SessionEvent) -> Result<()> {
        let next = step(self.mode, self.phase, event).ok_or_else(|| self.refusal())?;
        self.phase = next;
        if matches!(
            next,
            SessionPhase::Empty | SessionPhase::Lost | SessionPhase::Closed
        ) {
            self.store = None;
        }
        Ok(())
    }

    fn refusal(&self) -> DriverError {
        match self.phase {
            SessionPhase::Closed => closed(label::<S>()),
            SessionPhase::Lost => lost(label::<S>()),
            _ => worker_failed(label::<S>()),
        }
    }

    async fn work<T>(&mut self, job: Job<S::Store, T>) -> Result<T> {
        if self.phase == SessionPhase::Connecting {
            match self.server.connect().await {
                Ok(store) => {
                    self.store = Some(store);
                    self.fire(SessionEvent::Connected)?;
                }
                Err(error) => {
                    self.fire(SessionEvent::ConnectFail)?;
                    return Err(error);
                }
            }
        }
        let store = self
            .store
            .as_mut()
            .ok_or_else(|| worker_failed(label::<S>()))?;
        let done = job(store).await;
        let event = if store.is_lost() {
            SessionEvent::StoreLost
        } else {
            SessionEvent::Done
        };
        self.fire(event)?;
        done
    }

    async fn stop(&mut self, interrupt: DriverError) -> DriverError {
        if let Err(error) = self.fire(SessionEvent::Interrupt) {
            return error;
        }
        let Some(store) = &mut self.store else {
            return interrupt;
        };
        let stopped = tokio::time::timeout(STOP_WAIT, store.stop()).await;
        let (event, report) = if matches!(stopped, Ok(Ok(()))) {
            (SessionEvent::Stopped, interrupt)
        } else {
            let warning = format!(
                "{} The server did not confirm the stop, so the statement can still run there.",
                interrupt.message
            );
            (
                SessionEvent::StopFail,
                DriverError::new(interrupt.kind, warning),
            )
        };
        self.fire(event).err().unwrap_or(report)
    }

    async fn supervised<T>(
        &mut self,
        guard: &Guard,
        closing: &CancelSignal,
        job: Job<S::Store, T>,
    ) -> Result<T> {
        let interrupt = tokio::select! {
            biased;
            () = closing.wait() => cancelled(),
            () = guard.cancel.wait() => cancelled(),
            () = expired(guard.deadline) => timed_out(),
            done = self.work(job) => return done,
        };
        if let Some(results) = &guard.results {
            results.lock()?.interrupt(interrupt.clone());
            results.notify();
        }
        Err(self.stop(interrupt).await)
    }
}

struct CancelOnDrop(Option<Arc<CancelSignal>>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(cancel) = &self.0 {
            cancel.request();
        }
    }
}

pub(crate) struct Session<S: Server> {
    slot: Arc<tokio::sync::Mutex<Slot<S>>>,
    closing: Arc<CancelSignal>,
}

impl<S: Server> Session<S> {
    fn with(server: Arc<S>, store: Option<S::Store>, mode: SessionMode) -> Arc<Self> {
        let phase = match store {
            Some(_) => SessionPhase::Ready,
            None => SessionPhase::Empty,
        };
        Arc::new(Self {
            slot: Arc::new(tokio::sync::Mutex::new(Slot {
                server,
                store,
                mode,
                phase,
            })),
            closing: CancelSignal::new(),
        })
    }

    pub(crate) fn opened(server: Arc<S>, store: S::Store) -> Arc<Self> {
        Self::with(server, Some(store), SessionMode::Own)
    }

    pub(crate) fn on_demand(server: Arc<S>) -> Arc<Self> {
        Self::with(server, None, SessionMode::OnDemand)
    }

    pub(crate) async fn start<T: Send + 'static>(
        &self,
        guard: Guard,
        job: Job<S::Store, T>,
    ) -> Result<oneshot::Receiver<Result<T>>> {
        let mut slot = self.slot.clone().lock_owned().await;
        slot.fire(SessionEvent::Start)?;
        let closing = self.closing.clone();
        let (send, outcome) = oneshot::channel();
        tokio::spawn(async move {
            let result = slot.supervised(&guard, &closing, job).await;
            if let Some(results) = &guard.results {
                if let Ok(mut state) = results.lock() {
                    state.finish(result.as_ref().err().cloned());
                }
                results.notify();
            }
            drop(slot);
            drop(send.send(result));
        });
        Ok(outcome)
    }

    pub(crate) async fn call<T: Send + 'static>(
        &self,
        guard: Guard,
        job: Job<S::Store, T>,
    ) -> Result<T> {
        let mut abandoned = CancelOnDrop(Some(guard.cancel.clone()));
        let result = self
            .start(guard, job)
            .await?
            .await
            .map_err(|_| worker_failed(label::<S>()))?;
        abandoned.0 = None;
        result
    }

    pub(crate) fn request_stop(&self) {
        self.closing.request();
    }

    pub(crate) async fn ensure_open(&self) -> Result<()> {
        let slot = self.slot.lock().await;
        match slot.phase {
            SessionPhase::Closed | SessionPhase::Lost => Err(slot.refusal()),
            _ => Ok(()),
        }
    }

    pub(crate) async fn close(&self) -> Result<()> {
        self.request_stop();
        let mut slot = self.slot.lock().await;
        if slot.phase == SessionPhase::Closed {
            return Ok(());
        }
        slot.fire(SessionEvent::Close)
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
