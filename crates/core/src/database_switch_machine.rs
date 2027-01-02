use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DatabaseSwitchState {
    #[default]
    Settled,
    Switching,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseSwitchEvent {
    Requested,
    Reported,
}

impl DatabaseSwitchState {
    pub const ALL: [Self; 2] = [Self::Settled, Self::Switching];

    pub fn accepts_changes(self) -> bool {
        self == Self::Settled
    }
}

impl DatabaseSwitchEvent {
    pub const ALL: [Self; 2] = [Self::Requested, Self::Reported];
}

pub fn step(
    state: &DatabaseSwitchState,
    event: &DatabaseSwitchEvent,
) -> Result<DatabaseSwitchState, TransitionError<DatabaseSwitchState, DatabaseSwitchEvent>> {
    use DatabaseSwitchEvent as E;
    use DatabaseSwitchState as S;
    match (*state, *event) {
        (S::Settled, E::Requested) => Ok(S::Switching),
        (S::Switching, E::Reported) => Ok(S::Settled),
        _ => Err(TransitionError {
            state: *state,
            event: *event,
        }),
    }
}
