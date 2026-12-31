use crate::shutdown_machine::{ShutdownEvent, ShutdownState, step};
use choscordb_driver_api::ConnectionId;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShutdownSignal {
    ConnectionEnded(ConnectionId),
    HistoryWriteFailed(String),
    HistoryFlushed(u64),
    RequestFailed(u64, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShutdownStep {
    Wait,
    FlushHistory,
    Stop,
    Report { error: String, retryable: bool },
}

const FLUSH_TOKEN_START: u64 = 1 << 62;

#[derive(Debug, Default)]
pub struct Shutdown {
    state: ShutdownState,
    connections: HashSet<ConnectionId>,
    flush: Option<u64>,
    flushes: u64,
    lost_history: Option<String>,
}

impl Shutdown {
    pub fn refusal(&self) -> Option<&'static str> {
        self.state.refusal()
    }

    pub fn connection_opened(&mut self, connection: ConnectionId) {
        self.connections.insert(connection);
    }

    pub fn close(&mut self) -> Vec<ConnectionId> {
        if self.fire(ShutdownEvent::Close) {
            self.connections.iter().copied().collect()
        } else {
            Vec::new()
        }
    }

    pub fn advance(&mut self) -> ShutdownStep {
        if self.connections.is_empty() && self.fire(ShutdownEvent::Disconnected) {
            ShutdownStep::FlushHistory
        } else {
            ShutdownStep::Wait
        }
    }

    pub fn flush_token(&mut self) -> u64 {
        let token = FLUSH_TOKEN_START + self.flushes;
        self.flushes += 1;
        self.flush = Some(token);
        token
    }

    pub fn flush_refused(&mut self, error: String) -> ShutdownStep {
        self.flush = None;
        if self.fire(ShutdownEvent::FlushFailed) {
            ShutdownStep::Report {
                error,
                retryable: true,
            }
        } else {
            ShutdownStep::Wait
        }
    }

    pub fn discard(&mut self) {
        self.fire(ShutdownEvent::Discard);
    }

    pub fn observe(&mut self, signal: ShutdownSignal) -> ShutdownStep {
        match signal {
            ShutdownSignal::ConnectionEnded(connection) => {
                self.connections.remove(&connection);
                self.advance()
            }
            ShutdownSignal::HistoryWriteFailed(error) => {
                if self.state != ShutdownState::Open {
                    self.lost_history = Some(error);
                }
                ShutdownStep::Wait
            }
            ShutdownSignal::HistoryFlushed(token) if self.flush == Some(token) => self.flushed(),
            ShutdownSignal::RequestFailed(token, error) if self.flush == Some(token) => {
                self.flush_refused(error)
            }
            ShutdownSignal::HistoryFlushed(_) | ShutdownSignal::RequestFailed(..) => {
                ShutdownStep::Wait
            }
        }
    }

    fn flushed(&mut self) -> ShutdownStep {
        self.flush = None;
        match self.lost_history.take() {
            Some(lost) if self.fire(ShutdownEvent::HistoryLost) => ShutdownStep::Report {
                error: format!("Some query history was not saved: {lost}"),
                retryable: false,
            },
            None if self.fire(ShutdownEvent::Flushed) => ShutdownStep::Stop,
            _ => ShutdownStep::Wait,
        }
    }

    fn fire(&mut self, event: ShutdownEvent) -> bool {
        match step(&self.state, &event) {
            Ok(next) => {
                self.state = next;
                true
            }
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use choscordb_driver_api::Handle;

    fn connection(slot: u32) -> ConnectionId {
        Handle {
            slot,
            generation: 1,
        }
    }

    fn flushing() -> (Shutdown, u64) {
        let mut shutdown = Shutdown::default();
        assert!(shutdown.close().is_empty());
        assert_eq!(shutdown.advance(), ShutdownStep::FlushHistory);
        let token = shutdown.flush_token();
        (shutdown, token)
    }

    #[test]
    fn the_history_is_flushed_after_the_last_connection_ends() {
        let mut shutdown = Shutdown::default();
        shutdown.connection_opened(connection(1));
        shutdown.connection_opened(connection(2));
        assert_eq!(shutdown.close().len(), 2);
        assert_eq!(shutdown.advance(), ShutdownStep::Wait);
        assert_eq!(shutdown.refusal(), Some("Workspace is closing."));
        let ended = |slot| ShutdownSignal::ConnectionEnded(connection(slot));
        assert_eq!(shutdown.observe(ended(1)), ShutdownStep::Wait);
        assert_eq!(shutdown.observe(ended(2)), ShutdownStep::FlushHistory);
        let token = shutdown.flush_token();
        let stale = ShutdownSignal::HistoryFlushed(token + 1);
        assert_eq!(shutdown.observe(stale), ShutdownStep::Wait);
        let flushed = ShutdownSignal::HistoryFlushed(token);
        assert_eq!(shutdown.observe(flushed), ShutdownStep::Stop);
        assert_eq!(shutdown.refusal(), Some("Workspace is closed."));
    }

    #[test]
    fn a_connection_that_ends_while_the_workspace_is_open_starts_nothing() {
        let mut shutdown = Shutdown::default();
        shutdown.connection_opened(connection(1));
        let ended = ShutdownSignal::ConnectionEnded(connection(1));
        assert_eq!(shutdown.observe(ended), ShutdownStep::Wait);
        assert_eq!(shutdown.refusal(), None);
    }

    #[test]
    fn lost_history_is_reported_once_and_the_next_close_succeeds() {
        let (mut shutdown, token) = flushing();
        shutdown.observe(ShutdownSignal::HistoryWriteFailed("disk full".into()));
        assert_eq!(
            shutdown.observe(ShutdownSignal::HistoryFlushed(token)),
            ShutdownStep::Report {
                error: "Some query history was not saved: disk full".into(),
                retryable: false
            }
        );
        assert_eq!(shutdown.refusal(), None);
        shutdown.close();
        assert_eq!(shutdown.advance(), ShutdownStep::FlushHistory);
        let token = shutdown.flush_token();
        assert_eq!(
            shutdown.observe(ShutdownSignal::HistoryFlushed(token)),
            ShutdownStep::Stop
        );
    }

    #[test]
    fn a_failed_flush_opens_the_workspace_again_for_a_retry() {
        let (mut shutdown, token) = flushing();
        assert_eq!(
            shutdown.observe(ShutdownSignal::RequestFailed(token, "locked".into())),
            ShutdownStep::Report {
                error: "locked".into(),
                retryable: true
            }
        );
        assert_eq!(shutdown.refusal(), None);
    }

    #[test]
    fn the_user_can_close_without_the_history() {
        let (mut shutdown, token) = flushing();
        shutdown.discard();
        assert_eq!(shutdown.refusal(), Some("Workspace is closed."));
        assert_eq!(
            shutdown.observe(ShutdownSignal::HistoryFlushed(token)),
            ShutdownStep::Wait
        );
    }
}
