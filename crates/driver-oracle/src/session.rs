use crate::error::{from_oracle, worker_failed};
use choscordb_driver_api::{Cancellation, DriverError, ErrorKind, Result};
use std::sync::Arc;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interrupt {
    Cancelled,
    Timeout,
}

pub(crate) struct Guard<'a> {
    pub(crate) cancel: Option<&'a Cancellation>,
    pub(crate) deadline: Option<Instant>,
}

impl Guard<'_> {
    pub(crate) const NONE: Guard<'static> = Guard {
        cancel: None,
        deadline: None,
    };
}

async fn cancelled(cancel: Option<&Cancellation>) {
    match cancel {
        Some(cancel) => cancel.wait().await,
        None => std::future::pending().await,
    }
}

async fn expired(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

pub(crate) async fn blocking<T: Send + 'static>(
    conn: &Arc<oracle::Connection>,
    guard: Guard<'_>,
    job: impl FnOnce(&oracle::Connection) -> T + Send + 'static,
) -> Result<(T, Option<Interrupt>)> {
    let worker = conn.clone();
    let mut task = tokio::task::spawn_blocking(move || job(&worker));
    let interrupt = tokio::select! {
        biased;
        done = &mut task => return done.map(|value| (value, None)).map_err(|_| worker_failed()),
        () = cancelled(guard.cancel) => Interrupt::Cancelled,
        () = expired(guard.deadline) => Interrupt::Timeout,
    };
    let breaker = conn.clone();
    let interrupted = tokio::task::spawn_blocking(move || breaker.break_execution())
        .await
        .map_err(|_| worker_failed())?;
    let value = task.await.map_err(|_| worker_failed())?;
    interrupted.map_err(from_oracle)?;
    Ok((value, Some(interrupt)))
}

pub(crate) fn interrupted(interrupt: Interrupt) -> DriverError {
    match interrupt {
        Interrupt::Cancelled => DriverError::new(ErrorKind::Cancelled, "Oracle query cancelled"),
        Interrupt::Timeout => DriverError::new(ErrorKind::Timeout, "Oracle query timed out"),
    }
}

pub(crate) fn settle<T>(outcome: (oracle::Result<T>, Option<Interrupt>)) -> Result<T> {
    match outcome {
        (Ok(value), _) => Ok(value),
        (Err(error), Some(interrupt)) if crate::error::is_cancel(&error) => {
            Err(interrupted(interrupt))
        }
        (Err(error), _) => Err(from_oracle(error)),
    }
}

pub(crate) async fn call<T: Send + 'static>(
    conn: &Arc<oracle::Connection>,
    guard: Guard<'_>,
    job: impl FnOnce(&oracle::Connection) -> oracle::Result<T> + Send + 'static,
) -> Result<T> {
    settle(blocking(conn, guard, job).await?)
}
