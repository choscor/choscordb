use crate::{CancelHandle, Result};
use async_trait::async_trait;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct Cancellation {
    cancelled: AtomicBool,
    changed: tokio::sync::Notify,
}

impl Cancellation {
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
impl CancelHandle for Cancellation {
    async fn cancel(&self) -> Result<()> {
        self.request();
        Ok(())
    }
}
