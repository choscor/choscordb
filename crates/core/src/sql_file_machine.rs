use crate::SqlFileMode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SqlFilePhase {
    #[default]
    Ready,
    Beginning,
    Running,
    Committing,
    RollingBack,
    Finished,
    Failed,
    Lost,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SqlFileEvent {
    Start,
    Done,
    Refused,
    Stopped,
    Lost,
}

pub fn step(mode: SqlFileMode, phase: SqlFilePhase, event: SqlFileEvent) -> Option<SqlFilePhase> {
    use SqlFileEvent as E;
    use SqlFileMode as M;
    use SqlFilePhase as P;
    match (mode, phase, event) {
        (M::Transaction, P::Ready, E::Start) => Some(P::Beginning),
        (_, P::Ready, E::Start) => Some(P::Running),
        (M::Transaction, P::Beginning, E::Done) => Some(P::Running),
        (M::Transaction, P::Beginning, E::Refused) => Some(P::Failed),
        (M::Transaction, P::Running, E::Done) => Some(P::Committing),
        (_, P::Running, E::Done) => Some(P::Finished),
        (M::Transaction, P::Running | P::Committing, E::Refused) => Some(P::RollingBack),
        (M::Transaction, P::Beginning | P::Running, E::Stopped) => Some(P::RollingBack),
        (M::ContinueOnError, P::Running, E::Refused) => Some(P::Running),
        (_, P::Running, E::Refused | E::Stopped) => Some(P::Failed),
        (M::Transaction, P::Committing, E::Done) => Some(P::Finished),
        (M::Transaction, P::Committing, E::Lost) => Some(P::Unknown),
        (M::Transaction, P::RollingBack, E::Done | E::Refused) => Some(P::Failed),
        (M::Transaction, P::Beginning | P::RollingBack, E::Lost) | (_, P::Running, E::Lost) => {
            Some(P::Lost)
        }
        _ => None,
    }
}
