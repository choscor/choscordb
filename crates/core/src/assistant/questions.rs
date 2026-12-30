use crate::assistant_machine::AssistantEvent;
use crate::event_channel::EventSender;
use crate::{AssistantPreferences, ConnectionProfile, Event};
use choscordb_driver_api::DriverError;
use choscordb_sql_language::AssistantStatement;
use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::oneshot;

#[derive(Clone, PartialEq, Eq)]
pub struct AssistantQuestion {
    pub question: u64,
    pub title: String,
    pub reason: String,
    pub sql: String,
}

pub enum AssistantNotice {
    Preferences {
        request_token: u64,
        preferences: AssistantPreferences,
    },
    Asked(AssistantQuestion),
    Closed(u64),
    Stopped(DriverError),
}

impl AssistantQuestion {
    pub(super) fn new(
        profile: &ConnectionProfile,
        sql: &str,
        changes: bool,
        statement: AssistantStatement,
    ) -> Self {
        let name = &profile.name;
        let (title, reason) = match (changes, statement) {
            (false, _) => (
                format!("Let the assistant read data on {name}?"),
                "This connection asks before every statement. The assistant gets the rows that this statement returns.",
            ),
            (true, AssistantStatement::Read) => (
                format!("Let the assistant run a statement on {name}?"),
                "The statement looks like it only reads, but this server cannot block changes on a connection. If it does change data, you cannot undo it here.",
            ),
            (true, AssistantStatement::Change) => (
                format!("Let the assistant change {name}?"),
                "The statement can change data. The changes are saved when it completes, and you cannot undo them here.",
            ),
        };
        Self {
            question: 0,
            title,
            reason: match profile.tags().tag_label() {
                Some(environment) => format!("Environment: {environment}. {reason}"),
                None => reason.into(),
            },
            sql: sql.into(),
        }
    }
}

#[derive(Default)]
struct Open {
    last: u64,
    reply: Option<oneshot::Sender<bool>>,
}

#[derive(Default)]
pub(super) struct Questions {
    turn: tokio::sync::Mutex<()>,
    open: Mutex<Open>,
}

impl Questions {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn answer(&self, question: u64, approve: bool) -> bool {
        let mut open = self.open();
        open.last == question
            && open
                .reply
                .take()
                .is_some_and(|reply| reply.send(approve).is_ok())
    }

    pub(super) async fn ask(
        &self,
        events: &EventSender,
        mut asked: AssistantQuestion,
        interrupted: impl Future<Output = AssistantEvent>,
    ) -> AssistantEvent {
        tokio::pin!(interrupted);
        let turn = tokio::select! { biased;
            event = &mut interrupted => return event,
            turn = self.turn.lock() => turn,
        };
        let (reply, answer) = oneshot::channel();
        asked.question = {
            let mut open = self.open();
            open.last += 1;
            open.reply = Some(reply);
            open.last
        };
        let question = asked.question;
        if events
            .send(Event::Assistant(AssistantNotice::Asked(asked)))
            .await
            .is_err()
        {
            return AssistantEvent::Cancel;
        }
        let event = tokio::select! { biased;
            event = &mut interrupted => event,
            answer = answer => match answer {
                Ok(true) => AssistantEvent::Approve,
                Ok(false) => AssistantEvent::Deny,
                Err(_) => AssistantEvent::Cancel,
            },
        };
        self.open().reply = None;
        let closed = events
            .send(Event::Assistant(AssistantNotice::Closed(question)))
            .await;
        drop(turn);
        if closed.is_ok() {
            event
        } else {
            AssistantEvent::Cancel
        }
    }
}
