use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileFormState {
    Ready,
    Loading,
    Changing,
    ChangingToConnect,
    LoadingToConnect,
    Testing,
    Connecting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileFormEvent {
    Load,
    Change,
    ChangeToConnect,
    Test,
    Connect,
    Stored,
    Listed,
    Finished,
    Failed,
    Close,
}

impl ProfileFormState {
    pub const ALL: [Self; 7] = [
        Self::Ready,
        Self::Loading,
        Self::Changing,
        Self::ChangingToConnect,
        Self::LoadingToConnect,
        Self::Testing,
        Self::Connecting,
    ];
}

impl ProfileFormEvent {
    pub const ALL: [Self; 10] = [
        Self::Load,
        Self::Change,
        Self::ChangeToConnect,
        Self::Test,
        Self::Connect,
        Self::Stored,
        Self::Listed,
        Self::Finished,
        Self::Failed,
        Self::Close,
    ];
}

pub fn step(
    state: &ProfileFormState,
    event: &ProfileFormEvent,
) -> Result<ProfileFormState, TransitionError<ProfileFormState, ProfileFormEvent>> {
    use ProfileFormEvent as E;
    use ProfileFormState as S;
    match (*state, *event) {
        (S::Ready, E::Load) | (S::Changing, E::Stored) => Ok(S::Loading),
        (S::Ready, E::Change) => Ok(S::Changing),
        (S::Ready, E::ChangeToConnect) => Ok(S::ChangingToConnect),
        (S::Ready, E::Test) => Ok(S::Testing),
        (S::Ready, E::Connect) | (S::LoadingToConnect, E::Listed) => Ok(S::Connecting),
        (S::ChangingToConnect, E::Stored) => Ok(S::LoadingToConnect),
        (S::Loading, E::Listed) | (S::Testing | S::Connecting, E::Finished) => Ok(S::Ready),
        (S::Changing | S::ChangingToConnect, E::Close) => Ok(S::Changing),
        (S::Loading | S::LoadingToConnect, E::Close) => Ok(S::Loading),
        (S::Ready | S::Testing | S::Connecting, E::Close) => Ok(S::Ready),
        (state, E::Failed) if state != S::Ready => Ok(S::Ready),
        _ => Err(TransitionError {
            state: *state,
            event: *event,
        }),
    }
}
