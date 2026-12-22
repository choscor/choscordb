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

    pub const ALL: [Self; 32] = {
        let mut all = [Self::INITIAL; 32];
        let mut index = 0;
        while index < 32 {
            all[index] = Self {
                phase: RecoveryPhase::ALL[index / 4],
                closing: index % 4 >= 2,
                file_busy: index % 2 == 1,
            };
            index += 1;
        }
        all
    };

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

pub fn step(
    state: &RecoveryState,
    event: &RecoveryEvent,
) -> Result<(RecoveryState, RecoveryEffect), RecoveryTransitionError> {
    use RecoveryEffect as F;
    use RecoveryEvent as E;
    use RecoveryPhase as P;
    let RecoveryState {
        phase,
        closing,
        file_busy,
    } = *state;
    let save = if file_busy {
        (P::Dirty, F::None)
    } else {
        (P::Saving, F::SendSave)
    };
    let save_soon = if closing {
        save
    } else {
        (P::Dirty, F::ScheduleSave)
    };
    let settled = if closing && !file_busy {
        F::Close
    } else {
        F::None
    };
    let (closing, (phase, effect)) = match (phase, *event) {
        (P::Unstarted, E::Start) | (P::RestoreFailed, E::Retry) => {
            (closing, (P::Restoring, F::RequestRestore))
        }
        (P::Restoring, E::Restored) if closing => (closing, save),
        (P::Restoring, E::Restored) => (closing, (P::Clean, F::None)),
        (P::Restoring, E::Failed) => (closing, (P::RestoreFailed, F::None)),
        (P::Unstarted | P::RestoreFailed, E::StartEmpty) | (P::Dirty, E::FileFinished) => {
            (closing, save_soon)
        }
        (P::Clean | P::Dirty, E::Change) => (closing, (P::Dirty, F::ScheduleSave)),
        (P::Saving | P::SavingOutdated, E::Change) => (closing, (P::SavingOutdated, F::None)),
        (P::SaveFailed, E::Change) => (closing, (P::SaveFailed, F::None)),
        (P::Dirty, E::SaveDue)
        | (P::SavingOutdated, E::Saved)
        | (P::Clean | P::Dirty | P::SaveFailed, E::Retry) => (closing, save),
        (P::Saving, E::Saved) | (P::Clean, E::FileFinished) => (closing, (P::Clean, settled)),
        (P::Saving | P::SavingOutdated, E::Failed) => (closing, (P::SaveFailed, F::None)),
        (P::Unstarted | P::RestoreFailed, E::RequestClose) if !closing => {
            (true, (phase, F::ReportUnrestored))
        }
        (P::Clean | P::Dirty | P::SaveFailed, E::RequestClose) if !closing => (true, save),
        (_, E::RequestClose) => (true, (phase, F::None)),
        (P::Dirty | P::SaveFailed, E::CancelClose) => (false, (P::Dirty, F::ScheduleSave)),
        (P::RestoreFailed, E::CancelClose) => (false, (phase, F::ReportUnrestored)),
        (_, E::CancelClose) => (false, (phase, F::None)),
        (_, E::CloseWithoutRecovery) => (true, (phase, F::Close)),
        (_, E::SaveDue | E::FileFinished) => (closing, (phase, F::None)),
        _ => {
            return Err(TransitionError {
                state: *state,
                event: *event,
            });
        }
    };
    Ok((
        RecoveryState {
            phase,
            closing,
            file_busy,
        },
        effect,
    ))
}
