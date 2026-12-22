use crate::ffi;
use choscordb_core::recovery_machine::{RecoveryEffect, RecoveryEvent, RecoveryState, step};

pub struct RustWorkspaceRecovery(RecoveryState);

impl Default for RustWorkspaceRecovery {
    fn default() -> Self {
        Self(RecoveryState::INITIAL)
    }
}

impl Default for ffi::RecoveryEffectDto {
    fn default() -> Self {
        Self::None
    }
}

fn event(dto: ffi::RecoveryEventDto) -> Result<RecoveryEvent, String> {
    use ffi::RecoveryEventDto as D;
    Ok(match dto {
        D::Start => RecoveryEvent::Start,
        D::Restored => RecoveryEvent::Restored,
        D::Change => RecoveryEvent::Change,
        D::SaveDue => RecoveryEvent::SaveDue,
        D::FileFinished => RecoveryEvent::FileFinished,
        D::Saved => RecoveryEvent::Saved,
        D::Failed => RecoveryEvent::Failed,
        D::Retry => RecoveryEvent::Retry,
        D::StartEmpty => RecoveryEvent::StartEmpty,
        D::RequestClose => RecoveryEvent::RequestClose,
        D::CancelClose => RecoveryEvent::CancelClose,
        D::CloseWithoutRecovery => RecoveryEvent::CloseWithoutRecovery,
        _ => return Err(format!("Unknown recovery event {}.", dto.repr)),
    })
}

fn effect_dto(effect: RecoveryEffect) -> ffi::RecoveryEffectDto {
    use ffi::RecoveryEffectDto as D;
    match effect {
        RecoveryEffect::None => D::None,
        RecoveryEffect::RequestRestore => D::RequestRestore,
        RecoveryEffect::ScheduleSave => D::ScheduleSave,
        RecoveryEffect::SendSave => D::SendSave,
        RecoveryEffect::ReportUnrestored => D::ReportUnrestored,
        RecoveryEffect::Close => D::Close,
    }
}

pub fn workspace_recovery_new() -> Box<RustWorkspaceRecovery> {
    Box::default()
}

pub fn workspace_recovery_step(
    recovery: &mut RustWorkspaceRecovery,
    dto: ffi::RecoveryEventDto,
    file_busy: bool,
) -> ffi::RecoveryStepDto {
    let current = RecoveryState {
        file_busy,
        ..recovery.0
    };
    let result =
        event(dto).and_then(|event| step(&current, &event).map_err(|error| error.to_string()));
    let (allowed, effect, error) = match result {
        Ok((next, effect)) => {
            recovery.0 = next;
            (true, effect_dto(effect), String::new())
        }
        Err(error) => (false, ffi::RecoveryEffectDto::None, error),
    };
    ffi::RecoveryStepDto {
        allowed,
        effect,
        error,
    }
}

pub fn workspace_recovery_status(recovery: &RustWorkspaceRecovery) -> ffi::RecoveryStatusDto {
    ffi::RecoveryStatusDto {
        restored: recovery.0.restored(),
        editable: recovery.0.editable(),
        closing: recovery.0.closing,
        can_close: recovery.0.can_close(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffi::{RecoveryEffectDto as Effect, RecoveryEventDto as Event};

    #[test]
    fn an_event_that_the_state_does_not_allow_changes_nothing() {
        let mut recovery = workspace_recovery_new();
        let refused = workspace_recovery_step(&mut recovery, Event::Saved, false);
        assert!(!refused.allowed);
        assert!(!refused.error.is_empty());
        assert!(!workspace_recovery_status(&recovery).restored);
        let unknown = workspace_recovery_step(&mut recovery, Event { repr: 200 }, false);
        assert!(!unknown.allowed);
        let started = workspace_recovery_step(&mut recovery, Event::Start, false);
        assert!(started.allowed && started.effect == Effect::RequestRestore);
    }

    #[test]
    fn a_close_ends_only_when_the_work_is_stored() {
        let mut recovery = workspace_recovery_new();
        let mut fire = |event, busy| workspace_recovery_step(&mut recovery, event, busy).effect;
        assert!(fire(Event::Start, false) == Effect::RequestRestore);
        assert!(fire(Event::Restored, false) == Effect::None);
        assert!(fire(Event::Change, false) == Effect::ScheduleSave);
        assert!(fire(Event::RequestClose, false) == Effect::SendSave);
        assert!(fire(Event::Saved, false) == Effect::Close);
        assert!(workspace_recovery_status(&recovery).can_close);
    }
}
