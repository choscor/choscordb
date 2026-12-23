use crate::{CancelHandle, Result};
use async_trait::async_trait;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{future::Future, time::Duration};

const FIRST_REPEAT: Duration = Duration::from_millis(100);
const LAST_REPEAT: Duration = Duration::from_secs(1);

pub struct CancelRepeat {
    pause: Duration,
}

impl Default for CancelRepeat {
    fn default() -> Self {
        Self {
            pause: FIRST_REPEAT,
        }
    }
}

impl CancelRepeat {
    pub async fn wait<T>(&mut self, stopped: impl Future<Output = T>) -> Option<T> {
        let pause = self.pause;
        self.pause = (pause * 2).min(LAST_REPEAT);
        tokio::time::timeout(pause, stopped).await.ok()
    }
}

pub struct CancelSignal {
    cancelled: AtomicBool,
    changed: tokio::sync::Notify,
}

impl CancelSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            changed: tokio::sync::Notify::new(),
        })
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn request(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
    pub async fn wait(&self) {
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

#[async_trait]
impl CancelHandle for CancelSignal {
    async fn cancel(&self) -> Result<()> {
        self.request();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_repeat_waits_longer_each_time_up_to_its_limit() {
        let mut repeat = CancelRepeat::default();
        let mut waits = Vec::new();
        for _ in 0..6 {
            let started = tokio::time::Instant::now();
            assert_eq!(repeat.wait(std::future::pending::<()>()).await, None);
            waits.push(started.elapsed().as_millis());
        }
        assert_eq!(waits, [100, 200, 400, 800, 1000, 1000]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_repeat_returns_when_the_work_stops() {
        let started = tokio::time::Instant::now();
        assert_eq!(CancelRepeat::default().wait(async { 7 }).await, Some(7));
        assert!(started.elapsed().is_zero());
    }
}
