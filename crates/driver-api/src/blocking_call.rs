use crate::{CancelSignal, DriverError, Result};
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interrupt {
    Cancelled,
    Timeout,
}

pub struct CallGuard<'a> {
    pub cancel: Option<&'a CancelSignal>,
    pub deadline: Option<Instant>,
}

impl CallGuard<'_> {
    pub const NONE: CallGuard<'static> = CallGuard {
        cancel: None,
        deadline: None,
    };
}

async fn cancelled(cancel: Option<&CancelSignal>) {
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

pub async fn interruptible<T: Send + 'static>(
    guard: CallGuard<'_>,
    stopped: fn() -> DriverError,
    job: impl FnOnce() -> T + Send + 'static,
    interrupt: impl FnOnce() -> Result<()> + Send + 'static,
) -> Result<(T, Option<Interrupt>)> {
    let mut task = tokio::task::spawn_blocking(job);
    let reason = tokio::select! {
        biased;
        done = &mut task => return done.map(|value| (value, None)).map_err(|_| stopped()),
        () = cancelled(guard.cancel) => Interrupt::Cancelled,
        () = expired(guard.deadline) => Interrupt::Timeout,
    };
    let interrupted = tokio::task::spawn_blocking(interrupt)
        .await
        .map_err(|_| stopped())?;
    let value = task.await.map_err(|_| stopped())?;
    interrupted?;
    Ok((value, Some(reason)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorKind;
    use std::sync::mpsc;
    use std::time::Duration;

    fn stopped() -> DriverError {
        DriverError::new(ErrorKind::Internal, "stopped")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_limit_interrupts_the_job_and_names_its_reason() {
        let cancel = CancelSignal::new();
        cancel.request();
        let cases = [
            (Some(&*cancel), None, Interrupt::Cancelled),
            (
                None,
                Some(Instant::now() + Duration::from_millis(10)),
                Interrupt::Timeout,
            ),
        ];
        for (cancel, deadline, expected) in cases {
            let (stop, wait) = mpsc::channel();
            let (value, reason) = interruptible(
                CallGuard { cancel, deadline },
                stopped,
                move || wait.recv().is_ok(),
                move || stop.send(()).map_err(|_| stopped()),
            )
            .await
            .unwrap();
            assert!(value);
            assert_eq!(reason, Some(expected));
        }
    }

    #[tokio::test]
    async fn a_finished_job_is_not_interrupted() {
        let outcome = interruptible(CallGuard::NONE, stopped, || 7, || Err(stopped()))
            .await
            .unwrap();
        assert_eq!(outcome, (7, None));
    }

    #[tokio::test]
    async fn a_panicked_job_is_a_typed_error() {
        let error = interruptible(CallGuard::NONE, stopped, || panic!("job"), || Ok(()))
            .await
            .map(|((), _)| ())
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Internal);
    }
}
