use crate::error::{from_oracle, worker_failed};
pub(crate) use choscordb_driver_api::CallGuard as Guard;
use choscordb_driver_api::{DriverError, ErrorKind, Interrupt, Result, interruptible};
use std::sync::Arc;

pub(crate) async fn blocking<T: Send + 'static>(
    conn: &Arc<oracle::Connection>,
    guard: Guard<'_>,
    job: impl FnOnce(&oracle::Connection) -> T + Send + 'static,
) -> Result<(T, Option<Interrupt>)> {
    let (worker, breaker) = (conn.clone(), conn.clone());
    interruptible(
        guard,
        worker_failed,
        move || job(&worker),
        move || breaker.break_execution().map_err(from_oracle),
    )
    .await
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
