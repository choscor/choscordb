use crate::{RecoveryHint, RetryAction, recovery_hint};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Success,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Content,
    Empty,
    NoMatch,
    FailedPlaceholder,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Grid,
    Messages,
    Unchanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastVariant {
    Error,
    Success,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastSpec {
    pub variant: ToastVariant,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub tone: Tone,
    pub busy: bool,
    pub body: Body,
    pub pane: Pane,
    pub retry: RetryAction,
    pub message: String,
    pub toast: Option<ToastSpec>,
}

impl Presentation {
    pub fn idle(message: impl Into<String>) -> Self {
        Self {
            tone: Tone::Neutral,
            busy: false,
            body: Body::None,
            pane: Pane::Unchanged,
            retry: RetryAction::None,
            message: message.into(),
            toast: None,
        }
    }

    pub fn busy(message: impl Into<String>) -> Self {
        Self {
            busy: true,
            ..Self::idle(message)
        }
    }

    pub fn with_tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }

    pub fn with_body(self, body: Body) -> Self {
        Self { body, ..self }
    }

    pub fn with_pane(self, pane: Pane) -> Self {
        Self { pane, ..self }
    }

    pub fn failed(failure: &str, detail: &str, hint: RecoveryHint) -> Self {
        Self {
            tone: Tone::Error,
            body: Body::FailedPlaceholder,
            retry: RetryAction::Refresh,
            ..Self::idle(failure_message(failure, detail, hint))
        }
    }

    pub fn with_error_toast(self, title: &str) -> Self {
        self.with_toast(ToastVariant::Error, title)
    }

    pub fn with_toast(self, variant: ToastVariant, title: &str) -> Self {
        let text = body_after_title(title, &self.message).to_owned();
        Self {
            toast: Some(ToastSpec {
                variant,
                title: title.to_owned(),
                text,
            }),
            ..self
        }
    }
}

fn body_after_title<'a>(title: &str, message: &'a str) -> &'a str {
    match message.strip_prefix(title) {
        Some("") => "",
        Some(rest) => rest.strip_prefix('.').map_or(message, str::trim_start),
        None => message,
    }
}

pub fn failure_message(failure: &str, detail: &str, hint: RecoveryHint) -> String {
    let failure = failure.trim().trim_end_matches('.');
    let detail = detail.trim().trim_end_matches('.');
    let reason = if detail.is_empty() {
        failure.to_owned()
    } else {
        format!("{failure}: {detail}")
    };
    if has_hint(&reason) || gives_next_step(&reason) {
        format!("{reason}.")
    } else {
        format!("{reason}. {}", recovery_hint(hint))
    }
}

fn has_hint(reason: &str) -> bool {
    RecoveryHint::ALL.into_iter().any(|hint| {
        reason
            .strip_suffix(recovery_hint(hint).trim_end_matches('.'))
            .is_some_and(|before| before.ends_with(". "))
    })
}

const NEXT_STEP_OPENINGS: [&str; 16] = [
    "Ask ",
    "Check that ",
    "Check the ",
    "Choose ",
    "Close the ",
    "Correct ",
    "Disconnect ",
    "Free some ",
    "Install the ",
    "Open the ",
    "Remove the ",
    "Run ",
    "Split the ",
    "Turn off ",
    "Turn on ",
    "Use ",
];

fn gives_next_step(reason: &str) -> bool {
    reason.rsplit_once(". ").is_some_and(|(_, last)| {
        NEXT_STEP_OPENINGS
            .iter()
            .any(|opening| last.starts_with(opening))
    })
}

pub fn message_with_note(message: &str, note: &str) -> String {
    match message.rsplit_once(". ") {
        Some((cause, step)) if gives_next_step(message) => format!("{cause}. {note} {step}"),
        _ => format!("{message} {note}"),
    }
}

pub fn detail_or<'a>(detail: &'a str, default: &'a str) -> &'a str {
    match detail.trim() {
        "" => default,
        detail => detail,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionError<State, Event> {
    pub state: State,
    pub event: Event,
}

impl<State: fmt::Debug, Event: fmt::Debug> fmt::Display for TransitionError<State, Event> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:?} is not a valid event in the {:?} state",
            self.event, self.state
        )
    }
}

impl<State: fmt::Debug, Event: fmt::Debug> std::error::Error for TransitionError<State, Event> {}
