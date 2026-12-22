use choscordb_driver_api::TransitionError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryPhase {
    Unstarted,
    Restoring,
    RestoreFailed,
    Clean,
    Dirty,
    Saving,
    SavingOutdated,
    SaveFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryState {
    pub phase: RecoveryPhase,
    pub closing: bool,
    pub file_busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryEvent {
    Start,
    Restored,
    Change,
    SaveDue,
    FileFinished,
    Saved,
    Failed,
    Retry,
    StartEmpty,
    RequestClose,
    CancelClose,
    CloseWithoutRecovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryEffect {
    None,
    RequestRestore,
    ScheduleSave,
    SendSave,
    ReportUnrestored,
    Close,
}

pub type RecoveryTransitionError = TransitionError<RecoveryState, RecoveryEvent>;

impl RecoveryPhase {
    pub const ALL: [Self; 8] = [
        Self::Unstarted,
        Self::Restoring,
        Self::RestoreFailed,
        Self::Clean,
        Self::Dirty,
        Self::Saving,
        Self::SavingOutdated,
        Self::SaveFailed,
    ];
}

impl RecoveryState {
    pub const INITIAL: Self = Self {
        phase: RecoveryPhase::Unstarted,
        closing: false,
        file_busy: false,
    };

    pub fn all() -> Vec<Self> {
        RecoveryPhase::ALL
            .into_iter()
            .flat_map(|phase| {
                [(false, false), (false, true), (true, false), (true, true)].map(
                    |(closing, file_busy)| Self {
                        phase,
                        closing,
                        file_busy,
                    },
                )
            })
            .collect()
    }

    pub fn restored(&self) -> bool {
        !matches!(
            self.phase,
            RecoveryPhase::Unstarted | RecoveryPhase::Restoring | RecoveryPhase::RestoreFailed
        )
    }

    pub fn editable(&self) -> bool {
        self.restored() && !self.closing
    }

    pub fn can_close(&self) -> bool {
        self.phase == RecoveryPhase::Clean && self.closing && !self.file_busy
    }
}

impl RecoveryEvent {
    pub const ALL: [Self; 12] = [
        Self::Start,
        Self::Restored,
        Self::Change,
        Self::SaveDue,
        Self::FileFinished,
        Self::Saved,
        Self::Failed,
        Self::Retry,
        Self::StartEmpty,
        Self::RequestClose,
        Self::CancelClose,
        Self::CloseWithoutRecovery,
    ];
}

type Move = (RecoveryPhase, RecoveryEffect);

impl RecoveryState {
    fn save(&self) -> Move {
        if self.file_busy {
            (RecoveryPhase::Dirty, RecoveryEffect::None)
        } else {
            (RecoveryPhase::Saving, RecoveryEffect::SendSave)
        }
    }

    fn save_soon(&self) -> Move {
        if self.closing {
            self.save()
        } else {
            (RecoveryPhase::Dirty, RecoveryEffect::ScheduleSave)
        }
    }

    fn settle(&self) -> Move {
        let effect = if self.closing && !self.file_busy {
            RecoveryEffect::Close
        } else {
            RecoveryEffect::None
        };
        (RecoveryPhase::Clean, effect)
    }

    fn restore_step(&self, event: RecoveryEvent) -> Option<Move> {
        use RecoveryEffect as F;
        use RecoveryEvent as E;
        use RecoveryPhase as P;
        Some(match (self.phase, event) {
            (P::Unstarted, E::Start) | (P::RestoreFailed, E::Retry) => {
                (P::Restoring, F::RequestRestore)
            }
            (P::Restoring, E::Restored) if self.closing => self.save(),
            (P::Restoring, E::Restored) => (P::Clean, F::None),
            (P::Restoring, E::Failed) => (P::RestoreFailed, F::None),
            (P::Unstarted | P::RestoreFailed, E::StartEmpty) => self.save_soon(),
            _ => return None,
        })
    }

    fn work_step(&self, event: RecoveryEvent) -> Option<Move> {
        use RecoveryEffect as F;
        use RecoveryEvent as E;
        use RecoveryPhase as P;
        Some(match (self.phase, event) {
            (P::Dirty, E::FileFinished) => self.save_soon(),
            (P::Clean | P::Dirty, E::Change) => (P::Dirty, F::ScheduleSave),
            (P::Saving | P::SavingOutdated, E::Change) => (P::SavingOutdated, F::None),
            (P::SaveFailed, E::Change) if self.closing => (P::SaveFailed, F::None),
            (P::SaveFailed, E::Change) => (P::Dirty, F::ScheduleSave),
            (P::Dirty, E::SaveDue)
            | (P::SavingOutdated, E::Saved)
            | (P::Clean | P::Dirty | P::SaveFailed, E::Retry) => self.save(),
            (P::Saving, E::Saved) | (P::Clean, E::FileFinished) => self.settle(),
            (P::Saving | P::SavingOutdated, E::Failed) => (P::SaveFailed, F::None),
            (phase, E::SaveDue | E::FileFinished) => (phase, F::None),
            _ => return None,
        })
    }

    fn request_close(&self) -> Move {
        use RecoveryPhase as P;
        match self.phase {
            P::Unstarted | P::RestoreFailed if !self.closing => {
                (self.phase, RecoveryEffect::ReportUnrestored)
            }
            P::Clean | P::Dirty | P::SaveFailed if !self.closing => self.save(),
            phase => (phase, RecoveryEffect::None),
        }
    }

    fn cancel_close(&self) -> Move {
        use RecoveryPhase as P;
        match self.phase {
            P::Dirty | P::SaveFailed => (P::Dirty, RecoveryEffect::ScheduleSave),
            P::RestoreFailed => (self.phase, RecoveryEffect::ReportUnrestored),
            phase => (phase, RecoveryEffect::None),
        }
    }
}

pub fn step(
    state: &RecoveryState,
    event: &RecoveryEvent,
) -> Result<(RecoveryState, RecoveryEffect), RecoveryTransitionError> {
    let (closing, moved) = match *event {
        RecoveryEvent::RequestClose => (true, Some(state.request_close())),
        RecoveryEvent::CancelClose => (false, Some(state.cancel_close())),
        RecoveryEvent::CloseWithoutRecovery => (true, Some((state.phase, RecoveryEffect::Close))),
        work => (
            state.closing,
            state.restore_step(work).or_else(|| state.work_step(work)),
        ),
    };
    let (phase, effect) = moved.ok_or(TransitionError {
        state: *state,
        event: *event,
    })?;
    Ok((
        RecoveryState {
            phase,
            closing,
            file_busy: state.file_busy,
        },
        effect,
    ))
}
