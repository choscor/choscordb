use crate::{DriverError, ErrorKind, Result};
use std::future::{Future, poll_fn};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::task::Poll;

pub async fn contain_fault<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    let mut work = pin!(work);
    poll_fn(|context| {
        catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(context))).unwrap_or_else(|_| {
            Poll::Ready(Err(DriverError::new(
                ErrorKind::Disconnected,
                "An internal fault stopped the database operation. The connection is closed. \
                 The database can have the last change, so check your data. Then connect again.",
            )))
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_fault_after_a_wait_becomes_a_disconnected_error() {
        let outcome: Result<()> = contain_fault(async {
            tokio::task::yield_now().await;
            panic!("damaged reply");
        })
        .await;
        assert_eq!(outcome.unwrap_err().kind, ErrorKind::Disconnected);
        assert_eq!(contain_fault(async { Ok(7) }).await.unwrap(), 7);
    }
}
