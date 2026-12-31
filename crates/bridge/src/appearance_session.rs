use crate::ffi;
use choscordb_core::appearance_session::{
    AppearanceSession, Flush, Request, Restore, Step, Timer, editor_split,
};

#[derive(Default)]
pub struct RustAppearanceSession(AppearanceSession);

impl Default for ffi::AppearanceRequestDto {
    fn default() -> Self {
        Self::None
    }
}

impl Default for ffi::AppearanceRestoreDto {
    fn default() -> Self {
        Self::Nothing
    }
}

impl Default for ffi::AppearanceTimerDto {
    fn default() -> Self {
        Self::Keep
    }
}

impl Default for ffi::AppearanceFlushDto {
    fn default() -> Self {
        Self::Waiting
    }
}

fn dto(step: Step) -> ffi::AppearanceStepDto {
    use ffi::{
        AppearanceFlushDto as FlushDto, AppearanceRequestDto as RequestDto,
        AppearanceRestoreDto as RestoreDto, AppearanceTimerDto as TimerDto,
    };
    let (flush, flush_error) = match step.flush {
        Flush::Waiting => (FlushDto::Waiting, String::new()),
        Flush::Ready => (FlushDto::Ready, String::new()),
        Flush::Failed(error) => (FlushDto::Failed, error),
    };
    let save = step.save_result;
    ffi::AppearanceStepDto {
        accepted: true,
        adopt_reply: step.adopt_reply,
        adopt_defaults: step.adopt_defaults,
        restore: match step.restore {
            Restore::Nothing => RestoreDto::Nothing,
            Restore::Theme => RestoreDto::Theme,
            Restore::ThemeAndLayout => RestoreDto::ThemeAndLayout,
        },
        warning_changed: step.warning.is_some(),
        warning: step.warning.unwrap_or_default(),
        ready_changed: step.ready.is_some(),
        ready: step.ready.unwrap_or_default(),
        choices_loaded: step.choices_loaded,
        save_finished: save.is_some(),
        saved: save.as_ref().is_some_and(|save| save.saved),
        save_message: save.map(|save| save.message).unwrap_or_default(),
        timer: match step.timer {
            Timer::Keep => TimerDto::Keep,
            Timer::Start => TimerDto::Start,
            Timer::Stop => TimerDto::Stop,
        },
        submit: match step.submit {
            Request::None => RequestDto::None,
            Request::Load => RequestDto::Load,
            Request::Save => RequestDto::Save,
            Request::Reset => RequestDto::Reset,
            Request::AutomaticSave => RequestDto::AutomaticSave,
        },
        flush,
        flush_error,
    }
}

fn gated(result: Result<Step, Step>) -> ffi::AppearanceStepDto {
    let accepted = result.is_ok();
    ffi::AppearanceStepDto {
        accepted,
        ..dto(result.unwrap_or_else(|refused| refused))
    }
}

pub fn appearance_session_new() -> Box<RustAppearanceSession> {
    Box::default()
}

pub fn appearance_session_status(session: &RustAppearanceSession) -> ffi::AppearanceStatusDto {
    ffi::AppearanceStatusDto {
        loaded: session.0.loaded(),
        can_save: session.0.can_save(),
        saves_defaults: session.0.saves_defaults(),
        warning: session.0.warning().into(),
    }
}

pub fn appearance_session_step(
    session: &mut RustAppearanceSession,
    event: ffi::AppearanceEventDto,
) -> ffi::AppearanceStepDto {
    use ffi::AppearanceEventDto as Event;
    let session = &mut session.0;
    match event {
        Event::Load => dto(session.load()),
        Event::Reset => dto(session.reset()),
        Event::LayoutChanged => dto(session.layout_changed()),
        Event::SaveLayout => dto(session.save_layout()),
        Event::CancelPreview => dto(session.cancel_preview()),
        Event::ApplyPreview => dto(session.apply_preview()),
        Event::PreviewReset => gated(session.preview_reset()),
        Event::ResetLayout => gated(session.reset_layout()),
        Event::Flush => dto(session.flush()),
        Event::Close => dto(session.close()),
        _ => ffi::AppearanceStepDto {
            warning_changed: true,
            warning: format!("Unknown appearance event {}.", event.repr),
            ..Default::default()
        },
    }
}

pub fn appearance_session_preview(
    session: &mut RustAppearanceSession,
    theme: &str,
) -> ffi::AppearanceStepDto {
    gated(session.0.preview(crate::appearance_theme_valid(theme)))
}

pub fn appearance_session_replied(
    session: &mut RustAppearanceSession,
    has_saved: bool,
) -> ffi::AppearanceStepDto {
    dto(session.0.replied(has_saved))
}

pub fn appearance_session_failed(
    session: &mut RustAppearanceSession,
    error: &str,
) -> ffi::AppearanceStepDto {
    dto(session.0.failed(error))
}

pub fn appearance_editor_split(editor: u32, results: u32, current: u16) -> u16 {
    editor_split(editor, results).unwrap_or(current)
}
