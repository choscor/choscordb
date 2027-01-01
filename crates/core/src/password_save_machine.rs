use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PasswordSaveState {
    #[default]
    Waiting,
    Storing,
    Stored,
    Refused,
    Dropped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordSaveEvent {
    Connected,
    ConnectionEnded,
    Store,
    Refuse,
}

impl PasswordSaveState {
    pub const ALL: [Self; 5] = [
        Self::Waiting,
        Self::Storing,
        Self::Stored,
        Self::Refused,
        Self::Dropped,
    ];
}

impl PasswordSaveEvent {
    pub const ALL: [Self; 4] = [
        Self::Connected,
        Self::ConnectionEnded,
        Self::Store,
        Self::Refuse,
    ];
}

pub fn step(
    state: &PasswordSaveState,
    event: &PasswordSaveEvent,
) -> Result<PasswordSaveState, TransitionError<PasswordSaveState, PasswordSaveEvent>> {
    use PasswordSaveEvent as E;
    use PasswordSaveState as S;
    match (*state, *event) {
        (S::Waiting, E::Connected) => Ok(S::Storing),
        (S::Waiting, E::ConnectionEnded) => Ok(S::Dropped),
        (S::Storing, E::Store) => Ok(S::Stored),
        (S::Storing, E::Refuse) => Ok(S::Refused),
        _ => Err(TransitionError {
            state: *state,
            event: *event,
        }),
    }
}
