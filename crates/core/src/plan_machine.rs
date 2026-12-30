use crate::{ExecutionGate, SafetyLevel};
use choscordb_driver_api::{Body, Presentation, RecoveryHint, Tone, TransitionError, detail_or};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlanPhase {
    Closed,
    Estimating,
    Estimated,
    Unplanned,
    Measuring,
    Stopping,
    Measured,
    Stopped,
    Failed,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlanEvent {
    Open,
    Planned,
    PlanFailed,
    Measure,
    Finish,
    Fail,
    Stop,
    Disconnect,
    Close,
}

impl PlanPhase {
    pub const ALL: [Self; 10] = [
        Self::Closed,
        Self::Estimating,
        Self::Estimated,
        Self::Unplanned,
        Self::Measuring,
        Self::Stopping,
        Self::Measured,
        Self::Stopped,
        Self::Failed,
        Self::Lost,
    ];
}

impl PlanEvent {
    pub const ALL: [Self; 9] = [
        Self::Open,
        Self::Planned,
        Self::PlanFailed,
        Self::Measure,
        Self::Finish,
        Self::Fail,
        Self::Stop,
        Self::Disconnect,
        Self::Close,
    ];
}

pub type PlanTransitionError = TransitionError<PlanPhase, PlanEvent>;

pub fn step(phase: &PlanPhase, event: &PlanEvent) -> Result<PlanPhase, PlanTransitionError> {
    use PlanEvent as E;
    use PlanPhase as P;
    Ok(match (*phase, *event) {
        (P::Closed, E::Open) => P::Estimating,
        (P::Estimating, E::Planned) => P::Estimated,
        (P::Estimating, E::PlanFailed) => P::Unplanned,
        (P::Estimated | P::Measured | P::Stopped | P::Failed, E::Measure) => P::Measuring,
        (P::Measuring, E::Finish) => P::Measured,
        (P::Measuring, E::Fail) => P::Failed,
        (P::Measuring, E::Stop) => P::Stopping,
        (P::Stopping, E::Finish | E::Fail) => P::Stopped,
        (P::Estimating | P::Measuring | P::Stopping, E::Disconnect) => P::Lost,
        (P::Estimated | P::Measured | P::Stopped | P::Failed, E::Disconnect) => P::Lost,
        (open, E::Close) if open != P::Closed => P::Closed,
        _ => {
            return Err(TransitionError {
                state: *phase,
                event: *event,
            });
        }
    })
}

pub fn gate(level: SafetyLevel, reads_only: bool) -> ExecutionGate {
    if reads_only {
        level.gate(true, false)
    } else {
        ExecutionGate::Reject
    }
}

pub fn present(phase: &PlanPhase, detail: &str) -> Presentation {
    use PlanPhase as P;
    match phase {
        P::Closed => Presentation::idle(""),
        P::Estimating => Presentation::busy("Loading the query plan…"),
        P::Estimated => Presentation::idle(detail).with_body(Body::Content),
        P::Unplanned => {
            Presentation::failed("Could not load the plan", detail, RecoveryHint::CheckValue)
                .with_body(Body::Empty)
        }
        P::Measuring => Presentation::busy("Running the statement to measure each step…")
            .with_body(Body::Content),
        P::Stopping => Presentation::busy("Stopping the statement…").with_body(Body::Content),
        P::Measured => Presentation::idle(detail)
            .with_tone(Tone::Neutral)
            .with_body(Body::Content),
        P::Stopped => {
            Presentation::idle("Stopped. The statement was not measured.").with_body(Body::Content)
        }
        P::Failed => Presentation {
            tone: Tone::Error,
            ..Presentation::idle(detail_or(detail, "Could not measure the statement."))
        }
        .with_body(Body::Content),
        P::Lost => Presentation {
            tone: Tone::Error,
            ..Presentation::idle("The connection closed.")
        }
        .with_body(Body::Content),
    }
}
