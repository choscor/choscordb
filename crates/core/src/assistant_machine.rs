use choscordb_driver_api::TransitionError;
use choscordb_sql_language::AssistantStatement;
use choscordb_storage::{AssistantAccess, ExecutionGate, SafetyLevel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantPhase {
    Deciding,
    AskingRead,
    AskingChange,
    Reading,
    Changing,
    Answered,
    Failed,
    Refused,
    Stopped,
}

impl AssistantPhase {
    pub const ALL: [Self; 9] = [
        Self::Deciding,
        Self::AskingRead,
        Self::AskingChange,
        Self::Reading,
        Self::Changing,
        Self::Answered,
        Self::Failed,
        Self::Refused,
        Self::Stopped,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantEvent {
    RunRead,
    AskRead,
    AskChange,
    Refuse,
    Approve,
    Deny,
    Finish,
    Fail,
    Withdraw,
    Cancel,
    Expire,
}

impl AssistantEvent {
    pub const ALL: [Self; 11] = [
        Self::RunRead,
        Self::AskRead,
        Self::AskChange,
        Self::Refuse,
        Self::Approve,
        Self::Deny,
        Self::Finish,
        Self::Fail,
        Self::Withdraw,
        Self::Cancel,
        Self::Expire,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionLock {
    Available,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssistantGrant {
    pub enabled: bool,
    pub access: AssistantAccess,
    pub safety: SafetyLevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantRuling {
    RunRead,
    AskRead,
    AskChange,
    Refuse,
}

impl AssistantRuling {
    pub const ALL: [Self; 4] = [Self::RunRead, Self::AskRead, Self::AskChange, Self::Refuse];
}

impl From<AssistantRuling> for AssistantEvent {
    fn from(ruling: AssistantRuling) -> Self {
        match ruling {
            AssistantRuling::RunRead => Self::RunRead,
            AssistantRuling::AskRead => Self::AskRead,
            AssistantRuling::AskChange => Self::AskChange,
            AssistantRuling::Refuse => Self::Refuse,
        }
    }
}

pub fn rule(
    grant: AssistantGrant,
    statement: AssistantStatement,
    lock: SessionLock,
) -> AssistantRuling {
    if !grant.enabled || grant.access == AssistantAccess::Off {
        return AssistantRuling::Refuse;
    }
    let locked_read = statement == AssistantStatement::Read && lock == SessionLock::Available;
    match grant.safety.gate(locked_read, !locked_read) {
        ExecutionGate::Reject => AssistantRuling::Refuse,
        ExecutionGate::Run if locked_read => AssistantRuling::RunRead,
        ExecutionGate::Confirm if locked_read => AssistantRuling::AskRead,
        ExecutionGate::Run | ExecutionGate::Confirm
            if grant.access == AssistantAccess::AskBeforeChanges =>
        {
            AssistantRuling::AskChange
        }
        ExecutionGate::Run | ExecutionGate::Confirm => AssistantRuling::Refuse,
    }
}

pub fn holds(phase: AssistantPhase, ruling: AssistantRuling, approved: bool) -> bool {
    use AssistantPhase as P;
    use AssistantRuling as R;
    match phase {
        P::AskingRead => matches!(ruling, R::RunRead | R::AskRead),
        P::Reading => ruling == R::RunRead || (ruling == R::AskRead && approved),
        P::AskingChange => ruling == R::AskChange,
        P::Changing => ruling == R::AskChange && approved,
        P::Deciding | P::Answered | P::Failed | P::Refused | P::Stopped => true,
    }
}

pub fn step(
    phase: &AssistantPhase,
    event: &AssistantEvent,
) -> Result<AssistantPhase, TransitionError<AssistantPhase, AssistantEvent>> {
    use AssistantEvent as E;
    use AssistantPhase as P;
    match (*phase, *event) {
        (P::Deciding, E::RunRead) | (P::AskingRead, E::Approve) => Ok(P::Reading),
        (P::Deciding, E::AskRead) => Ok(P::AskingRead),
        (P::Deciding | P::Reading, E::AskChange) => Ok(P::AskingChange),
        (P::AskingChange, E::Approve) => Ok(P::Changing),
        (P::Deciding | P::Reading, E::Refuse)
        | (P::AskingRead | P::AskingChange, E::Deny | E::Withdraw | E::Expire) => Ok(P::Refused),
        (P::Reading | P::Changing, E::Finish) => Ok(P::Answered),
        (P::Reading | P::Changing, E::Fail) => Ok(P::Failed),
        (P::Reading | P::Changing, E::Withdraw | E::Expire)
        | (P::AskingRead | P::AskingChange | P::Reading | P::Changing, E::Cancel) => Ok(P::Stopped),
        _ => Err(TransitionError {
            state: *phase,
            event: *event,
        }),
    }
}
