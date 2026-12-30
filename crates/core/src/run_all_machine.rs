use choscordb_driver_api::TransitionError;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAllState {
    Idle,
    Running,
    Reading,
    Stopping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAllEvent {
    Start,
    MoreRows,
    NextResult,
    Succeeded,
    Failed,
    StopRequested,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAllEffect {
    None,
    Submit,
    ReadRest,
    OpenNextResult,
    End,
    EndEarly,
}

pub type RunAllTransitionError = TransitionError<RunAllState, RunAllEvent>;

impl RunAllState {
    pub const ALL: [Self; 4] = [Self::Idle, Self::Running, Self::Reading, Self::Stopping];
}

impl RunAllEvent {
    pub const ALL: [Self; 7] = [
        Self::Start,
        Self::MoreRows,
        Self::NextResult,
        Self::Succeeded,
        Self::Failed,
        Self::StopRequested,
        Self::Interrupted,
    ];
}

pub type RunAllMove = (RunAllState, RunAllEffect);

fn advance(waiting: bool) -> RunAllMove {
    if waiting {
        (RunAllState::Running, RunAllEffect::Submit)
    } else {
        (RunAllState::Idle, RunAllEffect::End)
    }
}

fn end(waiting: bool) -> RunAllMove {
    if waiting {
        (RunAllState::Idle, RunAllEffect::EndEarly)
    } else {
        (RunAllState::Idle, RunAllEffect::End)
    }
}

pub fn step(
    state: RunAllState,
    event: RunAllEvent,
    waiting: bool,
    stop_on_error: bool,
) -> Result<RunAllMove, RunAllTransitionError> {
    use RunAllEvent as E;
    use RunAllState as S;
    match (state, event) {
        (S::Idle, E::Start) if waiting => Ok(advance(waiting)),
        (_, E::Start) => Err(TransitionError { state, event }),
        (S::Idle, E::NextResult) => Ok((S::Running, RunAllEffect::OpenNextResult)),
        (S::Idle, _) => Ok((S::Idle, RunAllEffect::None)),
        (S::Stopping, E::StopRequested) => Ok((S::Stopping, RunAllEffect::None)),
        (S::Stopping, _) => Ok(end(waiting)),
        (S::Running | S::Reading, _) => Ok(step_active(state, event, waiting, stop_on_error)),
    }
}

fn step_active(
    state: RunAllState,
    event: RunAllEvent,
    waiting: bool,
    stop_on_error: bool,
) -> RunAllMove {
    use RunAllEvent as E;
    match event {
        E::MoreRows if state == RunAllState::Reading => (state, RunAllEffect::None),
        E::MoreRows if waiting => (RunAllState::Reading, RunAllEffect::ReadRest),
        E::MoreRows => (RunAllState::Idle, RunAllEffect::End),
        E::NextResult => (RunAllState::Running, RunAllEffect::OpenNextResult),
        E::StopRequested => (RunAllState::Stopping, RunAllEffect::None),
        E::Failed if stop_on_error => end(waiting),
        E::Succeeded | E::Failed => advance(waiting),
        E::Start | E::Interrupted => end(waiting),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunAllStatement {
    pub sql: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunAllStep {
    pub effect: RunAllEffect,
    pub statement: Option<RunAllStatement>,
    pub message: String,
}

#[derive(Debug)]
pub struct RunAll {
    state: RunAllState,
    waiting: VecDeque<RunAllStatement>,
}

impl Default for RunAll {
    fn default() -> Self {
        Self {
            state: RunAllState::Idle,
            waiting: VecDeque::new(),
        }
    }
}

impl RunAll {
    pub fn is_active(&self) -> bool {
        self.state != RunAllState::Idle
    }

    pub fn can_stop(&self) -> bool {
        matches!(self.state, RunAllState::Running | RunAllState::Reading)
    }

    pub fn start(
        &mut self,
        statements: Vec<RunAllStatement>,
    ) -> Result<RunAllStep, RunAllTransitionError> {
        let next = step(self.state, RunAllEvent::Start, !statements.is_empty(), true)?;
        self.waiting = statements.into();
        Ok(self.enter(next, String::new()))
    }

    pub fn report(
        &mut self,
        event: RunAllEvent,
        stop_on_error: bool,
    ) -> Result<RunAllStep, RunAllTransitionError> {
        let next = step(self.state, event, !self.waiting.is_empty(), stop_on_error)?;
        let message = match next.1 {
            RunAllEffect::ReadRest => "Reading all rows before the next statement…".into(),
            RunAllEffect::EndEarly => {
                let reason = if event == RunAllEvent::Failed && self.state != RunAllState::Stopping
                {
                    "Run all stopped at the failed statement."
                } else {
                    "Run all stopped."
                };
                match self.waiting.len() {
                    1 => format!("{reason} 1 statement did not run."),
                    count => format!("{reason} {count} statements did not run."),
                }
            }
            _ => String::new(),
        };
        Ok(self.enter(next, message))
    }

    fn enter(&mut self, (state, effect): RunAllMove, message: String) -> RunAllStep {
        self.state = state;
        let statement = match effect {
            RunAllEffect::Submit => self.waiting.pop_front(),
            RunAllEffect::EndEarly => {
                self.waiting.clear();
                None
            }
            _ => None,
        };
        RunAllStep {
            effect,
            statement,
            message,
        }
    }
}
