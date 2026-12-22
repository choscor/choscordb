use crate::{convert, ffi};
use choscordb_core::{Event, EventSignal, PageLease};
use choscordb_driver_api::Arena;
use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

pub const EVENT_DRAIN_BUDGET: usize = 64;

type Ready = Mutex<VecDeque<ffi::BridgeEvent>>;

pub(crate) struct EventForwarder {
    raw: mpsc::UnboundedSender<Event>,
    ready: Arc<Ready>,
    signal: Arc<EventSignal>,
    outstanding: usize,
}

impl EventForwarder {
    pub(crate) fn new(
        runtime: &tokio::runtime::Handle,
        leases: Arc<Mutex<Arena<PageLease>>>,
        signal: Arc<EventSignal>,
    ) -> Self {
        let (raw, mut received) = mpsc::unbounded_channel::<Event>();
        let ready = Arc::new(Ready::default());
        let (output, converted_signal) = (ready.clone(), signal.clone());
        runtime.spawn(async move {
            while let Some(event) = received.recv().await {
                let converted = catch_unwind(AssertUnwindSafe(|| convert::event(event, &leases)))
                    .unwrap_or_else(|_| failed());
                match output.lock() {
                    Ok(mut queue) => queue.push_back(converted),
                    Err(_) => return,
                }
                converted_signal.raise();
            }
        });
        Self {
            raw,
            ready,
            signal,
            outstanding: 0,
        }
    }
    pub(crate) fn has_capacity(&self) -> bool {
        self.outstanding < EVENT_DRAIN_BUDGET
    }
    pub(crate) fn send(&mut self, event: Event) -> Result<(), ()> {
        self.raw.send(event).map_err(|_| ())?;
        self.outstanding += 1;
        Ok(())
    }
    pub(crate) fn take(&mut self) -> Result<Vec<ffi::BridgeEvent>, ()> {
        let was_full = !self.has_capacity();
        let taken: Vec<_> = self.ready.lock().map_err(|_| ())?.drain(..).collect();
        self.outstanding -= taken.len();
        if was_full && self.has_capacity() {
            self.signal.raise();
        }
        Ok(taken)
    }
}

pub(crate) fn failed() -> ffi::BridgeEvent {
    ffi::BridgeEvent {
        kind: "bridge_failed".into(),
        error: "Internal event conversion failure".into(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn assert_wakes(signal: &Arc<EventSignal>, reason: &str) {
        let (woken, wake) = std::sync::mpsc::channel();
        let waiting = signal.clone();
        std::thread::spawn(move || woken.send(waiting.wait()));
        assert_eq!(
            wake.recv_timeout(Duration::from_secs(30)),
            Ok(true),
            "{reason}"
        );
        signal.acknowledge();
    }

    #[test]
    fn a_full_reader_wakes_again_after_it_makes_space() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let signal = Arc::<EventSignal>::default();
        let mut forwarder = EventForwarder::new(runtime.handle(), Arc::default(), signal.clone());
        let tokens: Vec<u64> = (1..=EVENT_DRAIN_BUDGET as u64).collect();
        for &request_token in &tokens {
            assert!(forwarder.has_capacity());
            forwarder
                .send(Event::HistoryFlushed { request_token })
                .unwrap();
        }
        assert!(!forwarder.has_capacity());
        assert!(forwarder.take().unwrap().is_empty());

        runtime.block_on(async {
            while forwarder.ready.lock().unwrap().len() < EVENT_DRAIN_BUDGET {
                tokio::task::yield_now().await;
            }
        });
        assert_wakes(&signal, "converted events must wake the reader");
        let shown: Vec<u64> = forwarder
            .take()
            .unwrap()
            .iter()
            .map(|event| event.request_token)
            .collect();
        assert_eq!(shown, tokens);
        assert!(forwarder.has_capacity());
        assert_wakes(&signal, "events that waited for space must wake the reader");
    }
}
