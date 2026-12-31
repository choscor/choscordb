use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShutdownState {
    #[default]
    Open,
    Disconnecting,
    Flushing,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShutdownEvent {
    Close,
    Disconnected,
    Flushed,
    HistoryLost,
    FlushFailed,
    Discard,
}

impl ShutdownState {
    pub const ALL: [Self; 4] = [
        Self::Open,
        Self::Disconnecting,
        Self::Flushing,
        Self::Stopped,
    ];

    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::Disconnecting | Self::Flushing => Some("Workspace is closing."),
            Self::Stopped => Some("Workspace is closed."),
        }
    }
}

impl ShutdownEvent {
    pub const ALL: [Self; 6] = [
        Self::Close,
        Self::Disconnected,
        Self::Flushed,
        Self::HistoryLost,
        Self::FlushFailed,
        Self::Discard,
    ];
}

pub fn step(
    state: &ShutdownState,
    event: &ShutdownEvent,
) -> Result<ShutdownState, TransitionError<ShutdownState, ShutdownEvent>> {
    use ShutdownEvent as E;
    use ShutdownState as S;
    match (*state, *event) {
        (S::Open, E::Close) => Ok(S::Disconnecting),
        (S::Disconnecting, E::Disconnected) => Ok(S::Flushing),
        (S::Flushing, E::Flushed) | (_, E::Discard) => Ok(S::Stopped),
        (S::Flushing, E::HistoryLost | E::FlushFailed) => Ok(S::Open),
        _ => Err(TransitionError {
            state: *state,
            event: *event,
        }),
    }
}
