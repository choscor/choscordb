use std::{sync::Arc, time::Duration};
use tokio::{
    sync::Notify,
    time::{Instant, timeout},
};

const QUIET_TIME: Duration = Duration::from_secs(2);
const LONGEST_DELAY: Duration = Duration::from_secs(5);

pub(crate) fn start(runtime: &tokio::runtime::Handle) -> Arc<Notify> {
    let released = Arc::new(Notify::new());
    runtime.spawn(return_after_releases(released.clone(), || {
        tokio::task::spawn_blocking(choscordb_diagnostics::return_unused_memory);
    }));
    released
}

async fn return_after_releases(released: Arc<Notify>, return_memory: impl Fn()) {
    loop {
        released.notified().await;
        let latest = Instant::now() + LONGEST_DELAY;
        while Instant::now() < latest && timeout(QUIET_TIME, released.notified()).await.is_ok() {}
        return_memory();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn pass(time: Duration) {
        tokio::task::yield_now().await;
        tokio::time::advance(time).await;
        tokio::task::yield_now().await;
    }

    fn counted() -> (Arc<Notify>, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
        let released = Arc::new(Notify::new());
        let returns = Arc::new(AtomicUsize::new(0));
        let count = returns.clone();
        let task = tokio::spawn(return_after_releases(released.clone(), move || {
            count.fetch_add(1, Ordering::Relaxed);
        }));
        (released, returns, task)
    }

    #[tokio::test(start_paused = true)]
    async fn an_idle_engine_does_no_work_and_close_releases_share_one_return() {
        let (released, returns, task) = counted();
        pass(LONGEST_DELAY * 100).await;
        assert_eq!(returns.load(Ordering::Relaxed), 0);
        for expected in 1..=2 {
            for _ in 0..4 {
                released.notify_one();
                pass(QUIET_TIME / 2).await;
                assert_eq!(returns.load(Ordering::Relaxed), expected - 1);
            }
            pass(LONGEST_DELAY * 100).await;
            assert_eq!(returns.load(Ordering::Relaxed), expected);
        }
        task.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn constant_releases_do_not_hold_the_memory() {
        let (released, returns, task) = counted();
        for _ in 0..120 {
            released.notify_one();
            pass(Duration::from_secs(1)).await;
        }
        let count = returns.load(Ordering::Relaxed);
        assert!((20..=24).contains(&count), "{count} returns");
        task.abort();
    }
}
