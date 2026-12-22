use choscordb_driver_api::{Presentation, RecoveryHint, Tone, TransitionError, recovery_hint};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinState {
    Idle,
    Connecting,
    Locating,
    Shown,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinEvent {
    Open,
    NavigatorReady,
    Found,
    ObjectMissing,
    LookupFailed,
    ConnectionLost,
    Close,
}

impl PinState {
    pub const ALL: [Self; 5] = [
        Self::Idle,
        Self::Connecting,
        Self::Locating,
        Self::Shown,
        Self::Failed,
    ];
}

impl PinEvent {
    pub const ALL: [Self; 7] = [
        Self::Open,
        Self::NavigatorReady,
        Self::Found,
        Self::ObjectMissing,
        Self::LookupFailed,
        Self::ConnectionLost,
        Self::Close,
    ];
}

pub fn step(
    state: &PinState,
    event: &PinEvent,
) -> Result<PinState, TransitionError<PinState, PinEvent>> {
    use PinEvent as E;
    use PinState as S;
    match (*state, *event) {
        (S::Idle | S::Shown | S::Failed, E::Open) => Ok(S::Connecting),
        (S::Connecting, E::NavigatorReady) => Ok(S::Locating),
        (S::Locating, E::Found) => Ok(S::Shown),
        (S::Locating, E::ObjectMissing | E::LookupFailed)
        | (S::Connecting | S::Locating, E::ConnectionLost) => Ok(S::Failed),
        (_, E::Close) => Ok(S::Idle),
        _ => Err(TransitionError {
            state: *state,
            event: *event,
        }),
    }
}

pub fn present(state: &PinState, detail: &str) -> Presentation {
    match state {
        PinState::Idle | PinState::Shown => Presentation::idle(""),
        PinState::Connecting | PinState::Locating => Presentation::busy("Opening the pin…"),
        PinState::Failed => {
            let hint = recovery_hint(RecoveryHint::ActivatePin);
            Presentation::idle(format!("{} {hint}", detail.trim()).trim()).with_tone(Tone::Error)
        }
    }
}
