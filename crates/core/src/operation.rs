use crate::{Event, QueryState};
use choscordb_driver_api::*;
use choscordb_export::Cancellation;
use std::{future::Future, sync::Arc, time::Duration};
use tokio::{sync::watch, time::Instant};

pub(crate) struct Control<'a> {
    pub query: QueryId,
    pub cancellation: &'a mut watch::Receiver<bool>,
    pub shutdown: &'a mut watch::Receiver<bool>,
    pub deadline: Option<Instant>,
    pub grace: Duration,
    pub events: &'a crate::actor::EventSink,
}
pub(crate) struct Outcome<T> {
    pub result: Result<T>,
    pub poisoned: bool,
}
impl<T> Outcome<T> {
    pub(crate) fn finished(result: Result<T>) -> Self {
        let poisoned = result.as_ref().is_err_and(session_lost);
        Self { result, poisoned }
    }
}
pub(crate) fn session_lost(error: &DriverError) -> bool {
    matches!(
        error.kind,
        ErrorKind::Disconnected | ErrorKind::OutcomeUnknown
    )
}
pub(crate) async fn signalled(receiver: &mut watch::Receiver<bool>) {
    loop {
        if *receiver.borrow_and_update() {
            return;
        }
        if receiver.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}
async fn settle<T>(
    cancel: &dyn CancelHandle,
    work: impl Future<Output = Result<T>>,
    grace: Duration,
) -> Option<(Result<()>, Result<T>)> {
    tokio::time::timeout(grace, async { tokio::join!(cancel.cancel(), work) })
        .await
        .ok()
}
pub(crate) struct Stops {
    pub cancellation: Cancellation,
    pub shutdown: watch::Receiver<bool>,
    pub grace: Duration,
}
pub(crate) fn connection_closing() -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        "The connection closed before the work ended.",
    )
}
fn did_not_stop(what: &str) -> DriverError {
    DriverError::new(
        ErrorKind::Disconnected,
        format!("The database did not stop {what} in time, so the connection closed."),
    )
}
impl Stops {
    pub(crate) fn check(&self, cancelled: &str) -> Result<()> {
        if *self.shutdown.borrow() {
            return Err(connection_closing());
        }
        if self.cancellation.is_cancelled() {
            return Err(DriverError::new(ErrorKind::Cancelled, cancelled));
        }
        Ok(())
    }
    pub(crate) async fn closed(&self) {
        signalled(&mut self.shutdown.clone()).await;
    }
    pub(crate) async fn until_closed<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::select! {
            biased;
            result = work => result,
            () = self.closed() => Err(connection_closing()),
        }
    }
    pub(crate) async fn interruptible<T>(
        &self,
        cancel: Arc<dyn CancelHandle>,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        tokio::pin!(work);
        let closing = tokio::select! {
            biased;
            result = &mut work => return result,
            () = self.closed() => true,
            () = self.cancellation.cancelled() => false,
        };
        let result = self.stop(&*cancel, work).await;
        result.map_err(|error| if closing { connection_closing() } else { error })
    }
    pub(crate) async fn abandonable<T>(
        &self,
        cancelled: &str,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        tokio::select! {
            biased;
            () = self.closed() => Err(connection_closing()),
            () = self.cancellation.cancelled() => {
                Err(DriverError::new(ErrorKind::Cancelled, cancelled))
            }
            result = work => result,
        }
    }
    pub(crate) async fn within<T>(
        &self,
        cancel: Arc<dyn CancelHandle>,
        cancelled: &str,
        deadline: Option<Instant>,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        self.check(cancelled)?;
        let expired = async {
            match deadline {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::pin!(work);
        let reason = tokio::select! {
            biased;
            () = self.closed() => connection_closing(),
            () = self.cancellation.cancelled() => DriverError::new(ErrorKind::Cancelled, cancelled),
            () = expired => DriverError::new(ErrorKind::Timeout, "The time limit ended."),
            result = &mut work => return result,
        };
        match self.stop(&*cancel, work).await {
            Err(error) if session_lost(&error) => Err(error),
            _ => Err(reason),
        }
    }
    pub(crate) async fn stop<T>(
        &self,
        cancel: &dyn CancelHandle,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        match settle(cancel, work, self.grace).await {
            Some((_, result)) => result,
            None => Err(did_not_stop("the work")),
        }
    }
}
fn stopped(reason: ErrorKind) -> DriverError {
    DriverError::new(
        reason,
        match reason {
            ErrorKind::Timeout => "Query timed out",
            ErrorKind::Disconnected => "Engine shutting down",
            _ => "Query cancelled",
        },
    )
}
pub(crate) async fn perform<T>(
    future: impl Future<Output = Result<T>>,
    cancel: Arc<dyn CancelHandle>,
    control: Control<'_>,
) -> Outcome<T> {
    let preflight = if *control.shutdown.borrow() {
        Some(ErrorKind::Disconnected)
    } else if *control.cancellation.borrow() {
        Some(ErrorKind::Cancelled)
    } else if control
        .deadline
        .is_some_and(|deadline| deadline <= Instant::now())
    {
        Some(ErrorKind::Timeout)
    } else {
        None
    };
    if let Some(reason) = preflight {
        return Outcome {
            result: Err(stopped(reason)),
            poisoned: false,
        };
    }
    tokio::pin!(future);
    let deadline = async {
        match control.deadline {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending::<()>().await,
        }
    };
    let reason = tokio::select! {
        biased;
        _ = signalled(control.shutdown) => ErrorKind::Disconnected,
        _ = signalled(control.cancellation) => ErrorKind::Cancelled,
        _ = deadline => ErrorKind::Timeout,
        result = &mut future => return Outcome::finished(result),
    };
    let settlement = settle(&*cancel, &mut future, control.grace);
    let notice = control.events.send(Event::QueryState {
        query: control.query,
        state: QueryState::Cancelling,
    });
    let (settled, _) = tokio::join!(settlement, notice);
    let poisoned = !matches!(settled, Some((Ok(()), _)));
    let error = if poisoned && reason != ErrorKind::Disconnected {
        did_not_stop("the query")
    } else {
        stopped(reason)
    };
    Outcome {
        result: Err(error),
        poisoned,
    }
}

pub(crate) async fn wait_capacity<T>(
    future: impl Future<Output = T>,
    cancellation: Option<&mut watch::Receiver<bool>>,
    shutdown: &mut watch::Receiver<bool>,
    deadline: Option<Instant>,
) -> Result<T> {
    let cancelled = async {
        if let Some(receiver) = cancellation {
            signalled(receiver).await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    let expired = async {
        if let Some(at) = deadline {
            tokio::time::sleep_until(at).await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    let kind = tokio::select! {
        biased;
        _ = signalled(shutdown) => ErrorKind::Disconnected,
        _ = cancelled => ErrorKind::Cancelled,
        _ = expired => ErrorKind::Timeout,
        value = future => return Ok(value),
    };
    Err(DriverError::new(kind, "Page memory wait stopped"))
}
