use crate::Event;
use crate::signal_machine::{SignalEvent, SignalPhase, step};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use tokio::sync::mpsc;

#[derive(Debug, Default)]
pub struct EventSignal {
    phase: Mutex<SignalPhase>,
    changed: Condvar,
}

impl EventSignal {
    fn phase(&self) -> MutexGuard<'_, SignalPhase> {
        self.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn fire(&self, event: SignalEvent) {
        let mut phase = self.phase();
        if let Some(next) = step(*phase, event) {
            *phase = next;
            drop(phase);
            if matches!(next, SignalPhase::Raised | SignalPhase::Closed) {
                self.changed.notify_all();
            }
        }
    }
    pub fn raise(&self) {
        self.fire(SignalEvent::Raise);
    }
    pub fn wait(&self) -> bool {
        let mut phase = self.phase();
        loop {
            if let Some(next) = step(*phase, SignalEvent::Wake) {
                *phase = next;
                return true;
            }
            if *phase == SignalPhase::Closed {
                return false;
            }
            phase = self
                .changed
                .wait(phase)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
    pub fn acknowledge(&self) {
        self.fire(SignalEvent::Acknowledge);
    }
    pub fn close(&self) {
        self.fire(SignalEvent::Close);
    }
}

#[derive(Clone)]
pub(crate) struct EventSender {
    sender: mpsc::Sender<Event>,
    signal: Arc<EventSignal>,
}

pub(crate) struct EventPermit<'a> {
    permit: mpsc::Permit<'a, Event>,
    signal: &'a EventSignal,
}

impl EventPermit<'_> {
    pub(crate) fn send(self, event: Event) {
        self.permit.send(event);
        self.signal.raise();
    }
}

pub(crate) fn event_channel(capacity: usize) -> (EventSender, mpsc::Receiver<Event>) {
    let (sender, receiver) = mpsc::channel(capacity);
    let signal = Arc::default();
    (EventSender { sender, signal }, receiver)
}

impl EventSender {
    pub(crate) fn signal(&self) -> &Arc<EventSignal> {
        &self.signal
    }
    pub(crate) async fn send(&self, event: Event) -> Result<(), mpsc::error::SendError<Event>> {
        self.sender.send(event).await?;
        self.signal.raise();
        Ok(())
    }
    #[expect(
        clippy::result_large_err,
        reason = "the caller gets its event back, as with the Tokio sender"
    )]
    pub(crate) fn try_send(&self, event: Event) -> Result<(), mpsc::error::TrySendError<Event>> {
        self.sender.try_send(event)?;
        self.signal.raise();
        Ok(())
    }
    pub(crate) async fn reserve(&self) -> Result<EventPermit<'_>, mpsc::error::SendError<()>> {
        let permit = self.sender.reserve().await?;
        Ok(EventPermit {
            permit,
            signal: &self.signal,
        })
    }
    pub(crate) fn try_reserve(&self) -> Result<EventPermit<'_>, mpsc::error::TrySendError<()>> {
        let permit = self.sender.try_reserve()?;
        Ok(EventPermit {
            permit,
            signal: &self.signal,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn one_wake_covers_each_raise_until_the_reader_acknowledges() {
        let signal = EventSignal::default();
        signal.raise();
        signal.raise();
        assert!(signal.wait());
        signal.raise();
        assert_eq!(*signal.phase(), SignalPhase::Delivered);
        signal.acknowledge();
        signal.raise();
        assert!(signal.wait());
    }

    #[test]
    fn close_ends_a_wait_and_stays_closed() {
        let signal = Arc::new(EventSignal::default());
        let waiting = std::thread::spawn({
            let signal = signal.clone();
            move || signal.wait()
        });
        signal.close();
        assert!(!waiting.join().unwrap());
        signal.acknowledge();
        signal.raise();
        assert!(!signal.wait());
    }

    #[test]
    fn no_item_stays_unread_when_senders_race_with_the_reader() {
        const ITEMS: usize = 20_000;
        let signal = Arc::new(EventSignal::default());
        let sent = Arc::new(AtomicUsize::new(0));
        let senders: Vec<_> = (0..4)
            .map(|_| {
                let (signal, sent) = (signal.clone(), sent.clone());
                std::thread::spawn(move || {
                    for _ in 0..ITEMS {
                        sent.fetch_add(1, Ordering::SeqCst);
                        signal.raise();
                    }
                })
            })
            .collect();
        let mut read = 0;
        while read < 4 * ITEMS {
            assert!(signal.wait());
            signal.acknowledge();
            read = sent.load(Ordering::SeqCst);
        }
        for sender in senders {
            sender.join().unwrap();
        }
    }

    #[tokio::test]
    async fn each_way_to_send_raises_the_signal() {
        let (sender, mut receiver) = event_channel(4);
        let event = || Event::HistoryFlushed { request_token: 1 };
        let taken = |signal: &EventSignal| {
            assert!(signal.wait());
            signal.acknowledge();
        };
        sender.send(event()).await.unwrap();
        taken(sender.signal());
        sender.try_send(event()).unwrap();
        taken(sender.signal());
        sender.reserve().await.unwrap().send(event());
        taken(sender.signal());
        sender.try_reserve().unwrap().send(event());
        taken(sender.signal());
        for _ in 0..4 {
            assert!(receiver.recv().await.is_some());
        }
        drop(receiver);
        assert!(sender.try_send(event()).is_err());
        assert_eq!(*sender.signal().phase(), SignalPhase::Idle);
    }
}
