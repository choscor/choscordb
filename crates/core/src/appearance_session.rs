use choscordb_driver_api::{RecoveryHint, failure_message, recovery_hint};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Request {
    #[default]
    None,
    Load,
    Save,
    Reset,
    AutomaticSave,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Restore {
    #[default]
    Nothing,
    Theme,
    ThemeAndLayout,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timer {
    #[default]
    Keep,
    Start,
    Stop,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Flush {
    #[default]
    Waiting,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveResult {
    pub saved: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub adopt_reply: bool,
    pub adopt_defaults: bool,
    pub restore: Restore,
    pub warning: Option<String>,
    pub ready: Option<bool>,
    pub choices_loaded: bool,
    pub save_result: Option<SaveResult>,
    pub timer: Timer,
    pub submit: Request,
    pub flush: Flush,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppearanceSession {
    request: Request,
    loaded: bool,
    automatic_saves: bool,
    previewing: bool,
    reset_preview: bool,
    dirty: bool,
    flush_requested: bool,
    warning: String,
}

impl AppearanceSession {
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn can_save(&self) -> bool {
        self.loaded && (self.automatic_saves || self.reset_preview)
    }

    pub fn saves_defaults(&self) -> bool {
        self.request == Request::Save && self.reset_preview
    }

    pub fn warning(&self) -> &str {
        &self.warning
    }

    fn submit(&mut self, request: Request) -> Step {
        self.request = request;
        if matches!(request, Request::Save | Request::AutomaticSave) {
            self.dirty = false;
        }
        Step {
            submit: request,
            timer: Timer::Stop,
            ..Step::default()
        }
    }

    pub fn load(&mut self) -> Step {
        if self.request != Request::None {
            return Step::default();
        }
        self.submit(Request::Load)
    }

    pub fn reset(&mut self) -> Step {
        if self.request != Request::None {
            return Step::default();
        }
        self.previewing = false;
        self.submit(Request::Reset)
    }

    pub fn layout_changed(&mut self) -> Step {
        if !self.loaded || !self.automatic_saves || self.previewing {
            return Step::default();
        }
        self.dirty = true;
        Step {
            timer: self.save_later(),
            ..Step::default()
        }
    }

    fn save_later(&self) -> Timer {
        if self.dirty && self.request == Request::None {
            Timer::Start
        } else {
            Timer::Keep
        }
    }

    pub fn save_layout(&mut self) -> Step {
        if !self.loaded || self.request != Request::None {
            return Step::default();
        }
        self.submit(Request::AutomaticSave)
    }

    pub fn preview(&mut self, theme_known: bool) -> Result<Step, Step> {
        let refused = |warning: &str| {
            Err(Step {
                warning: Some(warning.into()),
                ..Step::default()
            })
        };
        if !theme_known {
            return refused("Choose System, Light, or Dark.");
        }
        if !self.loaded || matches!(self.request, Request::Load | Request::Reset) {
            return refused("Appearance is still loading.");
        }
        if !self.can_save() {
            return refused(&self.warning);
        }
        self.previewing = true;
        Ok(Step {
            timer: Timer::Stop,
            warning: Some(if self.reset_preview {
                String::new()
            } else {
                self.warning.clone()
            }),
            ..Step::default()
        })
    }

    pub fn cancel_preview(&mut self) -> Step {
        self.reset_preview = false;
        self.previewing = false;
        Step {
            restore: Restore::Theme,
            warning: Some(self.warning.clone()),
            ready: Some(self.loaded),
            timer: self.save_later(),
            ..Step::default()
        }
    }

    pub fn apply_preview(&mut self) -> Step {
        let refused = |message: String| Step {
            save_result: Some(SaveResult {
                saved: false,
                message,
            }),
            ..Step::default()
        };
        if !self.can_save() {
            return refused(if self.warning.is_empty() {
                recovery_hint(RecoveryHint::RetryAppearanceBeforeSave).into()
            } else {
                self.warning.clone()
            });
        }
        if self.request != Request::None {
            return refused(format!(
                "The layout is still being saved. {}",
                recovery_hint(RecoveryHint::Retry)
            ));
        }
        self.submit(Request::Save)
    }

    pub fn preview_reset(&mut self) -> Result<Step, Step> {
        if !self.loaded || self.request != Request::None {
            return Err(Step {
                warning: Some(format!(
                    "Appearance settings are still loading or saving. {}",
                    recovery_hint(RecoveryHint::Retry)
                )),
                ..Step::default()
            });
        }
        self.reset_preview = true;
        self.previewing = true;
        Ok(Step {
            timer: Timer::Stop,
            warning: Some(String::new()),
            ready: Some(true),
            ..Step::default()
        })
    }

    pub fn reset_layout(&mut self) -> Result<Step, Step> {
        if self.previewing {
            return Err(Step {
                warning: Some(
                    "Apply or cancel the appearance preview before resetting layout.".into(),
                ),
                ..Step::default()
            });
        }
        if !self.can_save() || self.request != Request::None {
            return Err(Step::default());
        }
        Ok(self.submit(Request::AutomaticSave))
    }

    pub fn flush(&mut self) -> Step {
        let restore = if self.previewing {
            self.cancel_preview()
        } else {
            Step::default()
        };
        if self.request == Request::None && !self.dirty {
            return Step {
                flush: Flush::Ready,
                ..restore
            };
        }
        self.flush_requested = true;
        if self.request != Request::None {
            return restore;
        }
        let submitted = self.submit(Request::AutomaticSave);
        Step {
            timer: submitted.timer,
            submit: submitted.submit,
            ..restore
        }
    }

    pub fn close(&mut self) -> Step {
        self.automatic_saves = false;
        Step {
            timer: Timer::Stop,
            ..Step::default()
        }
    }

    fn flush_result(&mut self, result: Flush) -> Flush {
        if std::mem::take(&mut self.flush_requested) {
            result
        } else {
            Flush::Waiting
        }
    }

    pub fn replied(&mut self, has_saved: bool) -> Step {
        let request = std::mem::take(&mut self.request);
        match request {
            Request::None => Step::default(),
            Request::Load | Request::Reset => {
                self.loaded = true;
                self.automatic_saves = true;
                self.warning.clear();
                Step {
                    adopt_reply: has_saved,
                    adopt_defaults: !has_saved,
                    restore: Restore::ThemeAndLayout,
                    ready: Some(true),
                    choices_loaded: true,
                    warning: Some(String::new()),
                    flush: self.flush_result(Flush::Ready),
                    ..Step::default()
                }
            }
            Request::Save | Request::AutomaticSave => self.saved(request, has_saved),
        }
    }

    fn saved(&mut self, request: Request, has_saved: bool) -> Step {
        let mut step = Step {
            adopt_reply: has_saved,
            ..Step::default()
        };
        if has_saved {
            self.automatic_saves = true;
            self.warning.clear();
            step.warning = Some(String::new());
        }
        if request == Request::Save {
            step.restore = if std::mem::take(&mut self.reset_preview) {
                Restore::ThemeAndLayout
            } else {
                Restore::Theme
            };
            self.previewing = false;
            step.save_result = Some(SaveResult {
                saved: true,
                message: "Appearance saved.".into(),
            });
        }
        if self.flush_requested && self.dirty {
            step.submit = self.submit(Request::AutomaticSave).submit;
        } else {
            step.timer = self.save_later();
            step.flush = self.flush_result(Flush::Ready);
        }
        step
    }

    pub fn failed(&mut self, error: &str) -> Step {
        let request = std::mem::take(&mut self.request);
        let mut step = Step::default();
        match request {
            Request::None => return step,
            Request::Load => {
                self.loaded = true;
                self.automatic_saves = false;
                self.warning = failure_message(
                    "Could not load the appearance",
                    error,
                    RecoveryHint::RetryOrResetAppearance,
                );
                step.ready = Some(true);
                step.warning = Some(self.warning.clone());
            }
            Request::Save => {
                step.save_result = Some(SaveResult {
                    saved: false,
                    message: error.into(),
                });
            }
            Request::Reset => {
                step.warning = Some(failure_message(
                    "Could not reset the appearance",
                    error,
                    RecoveryHint::Retry,
                ));
            }
            Request::AutomaticSave => {
                self.dirty = true;
                if !self.flush_requested {
                    step.warning = Some(failure_message(
                        "Could not save the layout",
                        error,
                        RecoveryHint::Retry,
                    ));
                }
            }
        }
        step.flush = self.flush_result(Flush::Failed(error.into()));
        step
    }
}

const SPLIT_PARTS: u64 = 1000;
const SMALLEST_SPLIT: u64 = 100;

pub fn editor_split(editor: u32, results: u32) -> Option<u16> {
    let total = u64::from(editor) + u64::from(results);
    if editor == 0 || results == 0 {
        return None;
    }
    let share = (u64::from(editor) * SPLIT_PARTS + total / 2) / total;
    u16::try_from(share.clamp(SMALLEST_SPLIT, SPLIT_PARTS - SMALLEST_SPLIT)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> AppearanceSession {
        let mut session = AppearanceSession::default();
        assert_eq!(session.load().submit, Request::Load);
        let step = session.replied(true);
        assert!(step.adopt_reply && step.choices_loaded && step.ready == Some(true));
        assert_eq!(step.restore, Restore::ThemeAndLayout);
        session
    }

    #[test]
    fn a_closed_session_saves_no_later_change() {
        let mut session = loaded();
        session.layout_changed();
        assert_eq!(session.close().timer, Timer::Stop);
        assert_eq!(session.layout_changed(), Step::default());
    }

    #[test]
    fn a_layout_that_did_not_load_is_never_overwritten_by_an_automatic_save() {
        let mut session = AppearanceSession::default();
        session.load();
        let step = session.failed("disk");
        assert!(
            step.warning
                .unwrap()
                .starts_with("Could not load the appearance: disk.")
        );
        assert_eq!(session.layout_changed(), Step::default());
        assert!(!session.can_save());
        assert_eq!(session.reset_layout(), Err(Step::default()));
        assert!(!session.apply_preview().save_result.unwrap().saved);
        assert!(session.preview_reset().is_ok());
        assert!(session.can_save());
        assert_eq!(session.apply_preview().submit, Request::Save);
        assert!(session.saves_defaults());
        assert_eq!(session.replied(true).restore, Restore::ThemeAndLayout);
        assert_eq!(session.layout_changed().timer, Timer::Start);
    }

    #[test]
    fn a_change_during_a_save_is_saved_after_it() {
        let mut session = loaded();
        assert_eq!(session.layout_changed().timer, Timer::Start);
        assert_eq!(session.save_layout().submit, Request::AutomaticSave);
        assert_eq!(session.layout_changed().timer, Timer::Keep);
        assert_eq!(session.replied(true).timer, Timer::Start);
    }

    #[test]
    fn closing_waits_until_the_last_change_is_saved() {
        let mut session = loaded();
        assert_eq!(session.flush().flush, Flush::Ready);
        session.layout_changed();
        let step = session.flush();
        assert_eq!(
            (step.submit, step.flush),
            (Request::AutomaticSave, Flush::Waiting)
        );
        session.layout_changed();
        let step = session.replied(true);
        assert_eq!(
            (step.submit, step.flush),
            (Request::AutomaticSave, Flush::Waiting)
        );
        let step = session.replied(true);
        assert_eq!((step.submit, step.flush), (Request::None, Flush::Ready));
    }

    #[test]
    fn a_failed_save_keeps_the_change_and_is_reported_once() {
        let mut session = loaded();
        session.layout_changed();
        session.save_layout();
        let step = session.failed("full");
        assert_eq!(step.flush, Flush::Waiting);
        assert_eq!(
            step.warning.unwrap(),
            "Could not save the layout: full. Retry."
        );
        session.flush();
        let step = session.failed("full");
        assert_eq!(step.flush, Flush::Failed("full".into()));
        assert_eq!(step.warning, None);
        assert_eq!(session.flush().submit, Request::AutomaticSave);
    }

    #[test]
    fn a_preview_holds_back_the_layout_until_it_ends() {
        let mut session = loaded();
        session.layout_changed();
        assert!(session.preview(false).is_err());
        assert_eq!(session.preview(true).unwrap().timer, Timer::Stop);
        assert_eq!(session.layout_changed(), Step::default());
        assert!(session.reset_layout().unwrap_err().warning.is_some());
        let step = session.cancel_preview();
        assert_eq!((step.restore, step.timer), (Restore::Theme, Timer::Start));
    }

    #[test]
    fn closing_during_a_preview_restores_the_saved_theme_first() {
        let mut session = loaded();
        session.preview(true).unwrap();
        let step = session.flush();
        assert_eq!((step.restore, step.flush), (Restore::Theme, Flush::Ready));
    }

    #[test]
    fn only_one_request_runs_at_a_time() {
        let mut session = loaded();
        session.reset();
        assert_eq!(session.load(), Step::default());
        assert_eq!(session.reset(), Step::default());
        assert_eq!(session.save_layout(), Step::default());
        assert!(session.preview(true).is_err());
        assert!(session.preview_reset().is_err());
        assert!(!session.apply_preview().save_result.unwrap().saved);
        let step = session.replied(false);
        assert!(step.adopt_defaults && !step.adopt_reply);
    }

    #[test]
    fn a_late_reply_without_a_request_changes_nothing() {
        let mut session = loaded();
        let before = session.clone();
        assert_eq!(session.replied(true), Step::default());
        assert_eq!(session.failed("late"), Step::default());
        assert_eq!(session, before);
    }

    #[test]
    fn the_editor_split_stays_inside_its_limits() {
        assert_eq!(editor_split(0, 0), None);
        assert_eq!(editor_split(1, 1), Some(500));
        assert_eq!(editor_split(0, 10), None);
        assert_eq!(editor_split(10, 0), None);
        assert_eq!(editor_split(u32::MAX, u32::MAX), Some(500));
    }
}
