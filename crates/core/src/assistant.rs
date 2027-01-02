mod objects;
mod policy;
mod questions;
mod session;

pub(crate) use policy::Policy;
pub use questions::{AssistantNotice, AssistantQuestion};

use crate::assistant_machine::{
    AssistantEvent, AssistantPhase, AssistantRuling, SessionLock, holds, rule, step,
};
use crate::event_channel::EventSender;
use crate::query_history::Ticket;
use crate::{ConnectionProfile, Engine, Event, HistoryStatus, SubmitError, profiles};
use choscordb_assistant::{Databases, Link, StatementCall, ToolCall, ToolFailure};
use choscordb_driver_api::{CancelSignal, DatabaseDriver, DriverError, ErrorKind, QueryId};
use choscordb_sql_language::{AssistantStatement, SqlDialect, assistant_statement};
use questions::Questions;
use serde_json::{Value, json};
pub(crate) use session::Opened;
use session::Ran;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::time::Instant;

pub const ASSISTANT_ENDPOINT_FILE: &str = "assistant.json";

const MAX_SESSIONS: usize = 4;
const RUN_LIMIT: Duration = Duration::from_secs(30);
const ANSWER_LIMIT: Duration = Duration::from_secs(300);
const NOT_SHARED: &str = "No connection with this id is shared with assistants. Call list_connections to see the ones that are.";
const ASSISTANT_QUERY: QueryId = QueryId {
    slot: u32::MAX,
    generation: 1,
};

pub(crate) struct Service {
    policy: watch::Receiver<Arc<Policy>>,
    commands: mpsc::Sender<profiles::Command>,
    drivers: HashMap<&'static str, Arc<dyn DatabaseDriver>>,
    events: EventSender,
    questions: Questions,
    sessions: Semaphore,
    history_memory: Arc<AtomicUsize>,
    object_key: String,
}

struct Limits<'a> {
    stop: &'a CancelSignal,
    deadline: Instant,
}

struct Run<'a> {
    service: &'a Service,
    profile: Arc<ConnectionProfile>,
    statement: AssistantStatement,
    lock: SessionLock,
    phase: AssistantPhase,
    approved: bool,
}

impl Run<'_> {
    fn ruling(&self) -> AssistantRuling {
        self.service
            .policy
            .borrow()
            .grant(&self.profile)
            .map_or(AssistantRuling::Refuse, |grant| {
                rule(grant, self.statement, self.lock)
            })
    }

    fn holds(&self) -> bool {
        holds(self.phase, self.ruling(), self.approved)
    }

    fn apply(&mut self, event: AssistantEvent) -> Result<(), ToolFailure> {
        self.phase = step(&self.phase, &event)
            .map_err(|_| ToolFailure("ChoscorDB stopped this call.".into()))?;
        match event {
            AssistantEvent::Approve => self.approved = true,
            AssistantEvent::AskRead | AssistantEvent::AskChange => self.approved = false,
            _ => {}
        }
        Ok(())
    }

    async fn interrupted(&self, limits: &Limits<'_>) -> AssistantEvent {
        let mut policy = self.service.policy.clone();
        let withdrawn = async {
            while self.holds() {
                if policy.changed().await.is_err() {
                    break;
                }
            }
        };
        tokio::select! { biased;
            () = withdrawn => AssistantEvent::Withdraw,
            () = limits.stop.wait() => AssistantEvent::Cancel,
            () = tokio::time::sleep_until(limits.deadline) => AssistantEvent::Expire,
        }
    }

    async fn ask(&self, sql: &str, stop: &CancelSignal) -> AssistantEvent {
        let limits = Limits {
            stop,
            deadline: Instant::now() + ANSWER_LIMIT,
        };
        let changes = self.phase == AssistantPhase::AskingChange;
        let answer = self
            .service
            .questions
            .ask(
                &self.service.events,
                AssistantQuestion::new(&self.profile, sql, changes, self.statement),
                self.interrupted(&limits),
            )
            .await;
        match answer {
            AssistantEvent::Approve if !self.holds() => AssistantEvent::Withdraw,
            event => event,
        }
    }

    async fn settle(&self, ran: Ran, mut history: Ticket, changes: bool) -> Attempt {
        match ran {
            Ran::Done(answer, rows) => {
                history.finish(HistoryStatus::Completed, rows).await;
                if self.holds() {
                    Attempt::Ended(AssistantEvent::Finish, Ok(answer))
                } else {
                    let event = AssistantEvent::Withdraw;
                    Attempt::Ended(event, Err(stopped(event, changes, true)))
                }
            }
            Ran::Failed(error) => {
                history.fail(error.kind).await;
                Attempt::Ended(AssistantEvent::Fail, Err(ToolFailure(error.message)))
            }
            Ran::Interrupted(event, completed) => {
                let status = if completed {
                    HistoryStatus::Completed
                } else {
                    HistoryStatus::Cancelled
                };
                history.finish(status, None).await;
                Attempt::Ended(event, Err(stopped(event, changes, completed)))
            }
        }
    }
}

fn dialect(profile: &ConnectionProfile, sql_mode: &str) -> SqlDialect {
    SqlDialect::for_driver(profile.configuration.driver_id(), sql_mode)
}

fn classify(sql: &str, dialect: SqlDialect) -> Result<AssistantStatement, ToolFailure> {
    assistant_statement(sql, dialect).map_err(|error| ToolFailure(error.to_string()))
}

fn refusal(event: AssistantEvent) -> ToolFailure {
    ToolFailure(
        match event {
            AssistantEvent::Deny => "The person did not approve the statement. Do not send it again unless they ask for it.",
            AssistantEvent::Expire => "The person did not answer in time. The statement did not run.",
            AssistantEvent::Withdraw => "The person changed what assistants can do on this connection. The statement did not run.",
            AssistantEvent::Cancel => "The call was cancelled. The statement did not run.",
            _ => "This connection does not allow this statement for assistants. The person can change that in ChoscorDB, in the connection settings.",
        }
        .into(),
    )
}

fn stopped(event: AssistantEvent, changes: bool, completed: bool) -> ToolFailure {
    let reason = match event {
        AssistantEvent::Withdraw => {
            "The person changed what assistants can do on this connection, so the statement was stopped."
        }
        AssistantEvent::Expire => {
            "The statement was stopped because it took longer than 30 seconds."
        }
        _ => "The call was cancelled.",
    };
    let effect = match (changes, completed) {
        (false, _) => "",
        (true, true) => " It had already completed, and its changes are saved.",
        (true, false) => " It is not certain if it changed data. Check before you send it again.",
    };
    ToolFailure(format!("{reason}{effect}"))
}

impl Service {
    async fn refresh(&self) -> Result<Arc<Policy>, ToolFailure> {
        let unavailable = || ToolFailure("ChoscorDB could not read its saved connections.".into());
        let (reply, response) = oneshot::channel();
        self.commands
            .send(profiles::Command::AssistantPolicy(reply))
            .await
            .map_err(|_| unavailable())?;
        response
            .await
            .map_err(|_| unavailable())?
            .map_err(|_| unavailable())?;
        Ok(self.policy.borrow().clone())
    }

    fn connections(&self, policy: &Policy) -> Value {
        let connections: Vec<_> = policy
            .shared()
            .map(|(profile, grant)| {
                let ruling = |statement| rule(grant, statement, SessionLock::Available);
                json!({
                    "id": profile.id,
                    "name": profile.name,
                    "database_type": profile.configuration.driver_id(),
                    "environment": profile.tags().tag_label(),
                    "reads": match ruling(AssistantStatement::Read) {
                        AssistantRuling::RunRead => "allowed",
                        AssistantRuling::Refuse => "not allowed",
                        AssistantRuling::AskRead | AssistantRuling::AskChange => "the person approves each one",
                    },
                    "changes": match ruling(AssistantStatement::Change) {
                        AssistantRuling::AskChange => "the person approves each one",
                        _ => "not allowed",
                    },
                })
            })
            .collect();
        json!({"connections": connections})
    }

    async fn statement(
        &self,
        call: StatementCall,
        may_change: bool,
        stop: &CancelSignal,
    ) -> Result<Value, ToolFailure> {
        let policy = self.refresh().await?;
        let profile = policy
            .profile(&call.connection)
            .ok_or_else(|| ToolFailure(NOT_SHARED.into()))?;
        let statement = classify(&call.sql, dialect(&profile, ""))?;
        if statement == AssistantStatement::Change && !may_change {
            return Err(ToolFailure(
                "This statement can change data or reach outside the database. Use run_change, so that the person can approve it.".into(),
            ));
        }
        let mut run = Run {
            service: self,
            profile,
            statement,
            lock: SessionLock::Available,
            phase: AssistantPhase::Deciding,
            approved: false,
        };
        loop {
            let (event, outcome) = match run.phase {
                AssistantPhase::Deciding => (run.ruling().into(), None),
                AssistantPhase::AskingRead | AssistantPhase::AskingChange => {
                    (run.ask(&call.sql, stop).await, None)
                }
                _ => match self.attempt(&run, &call, stop).await {
                    Attempt::Decide(statement, lock) => {
                        run.statement = statement;
                        run.lock = lock;
                        (run.ruling().into(), None)
                    }
                    Attempt::Ended(event, outcome) => (event, Some(outcome)),
                },
            };
            run.apply(event)?;
            if let Some(outcome) = outcome {
                return outcome;
            }
            if run.phase == AssistantPhase::Refused || run.phase == AssistantPhase::Stopped {
                return Err(refusal(event));
            }
        }
    }

    async fn attempt(&self, run: &Run<'_>, call: &StatementCall, stop: &CancelSignal) -> Attempt {
        let changes = run.phase == AssistantPhase::Changing;
        let mut limits = Limits {
            stop,
            deadline: Instant::now() + ANSWER_LIMIT,
        };
        let opened = tokio::select! { biased;
            event = run.interrupted(&limits) => {
                return Attempt::Ended(event, Err(refusal(event)));
            }
            opened = async {
                let permit = self.sessions.acquire().await;
                (permit, self.open(&run.profile, !changes).await)
            } => opened,
        };
        let (permit, connection, sql_mode) = match opened {
            (permit, Ok(Opened::Ready(connection, sql_mode))) => (permit, connection, sql_mode),
            (_, Ok(Opened::CannotLock)) => {
                return Attempt::Decide(run.statement, SessionLock::Unavailable);
            }
            (_, Err(failure)) => return Attempt::Ended(AssistantEvent::Fail, Err(failure)),
        };
        match classify(&call.sql, dialect(&run.profile, &sql_mode)) {
            Err(failure) => return Attempt::Ended(AssistantEvent::Fail, Err(failure)),
            Ok(AssistantStatement::Change) if !changes => {
                return Attempt::Decide(AssistantStatement::Change, run.lock);
            }
            Ok(_) => {}
        }
        limits.deadline = Instant::now() + RUN_LIMIT;
        let history = self.history(&run.profile, &call.sql);
        let ran = session::run(
            connection,
            &call.sql,
            call.max_rows,
            changes,
            run.interrupted(&limits),
        )
        .await;
        drop(permit);
        run.settle(ran, history, changes).await
    }

    fn history(&self, profile: &ConnectionProfile, sql: &str) -> Ticket {
        Ticket::new(
            ASSISTANT_QUERY,
            Arc::new(sql.to_owned()),
            Some(profile.id.clone()),
            self.history_memory.clone(),
            self.commands.clone(),
            self.events.clone(),
        )
        .by_assistant()
    }

    async fn open(
        &self,
        profile: &ConnectionProfile,
        read_only: bool,
    ) -> Result<Opened, ToolFailure> {
        let unavailable = || {
            ToolFailure(format!(
                "ChoscorDB could not open the connection {}. The person can open it in ChoscorDB to see the reason.",
                profile.name
            ))
        };
        let driver = self
            .drivers
            .get(profile.configuration.driver_id())
            .ok_or_else(unavailable)?;
        profiles::open_for_assistant(&self.commands, driver.as_ref(), profile, read_only)
            .await
            .map_err(|error| match error.kind {
                ErrorKind::Unsupported => ToolFailure(error.message),
                _ => unavailable(),
            })
    }
}

enum Attempt {
    Decide(AssistantStatement, SessionLock),
    Ended(AssistantEvent, Result<Value, ToolFailure>),
}

#[async_trait::async_trait]
impl Databases for Service {
    async fn call(&self, call: ToolCall, stop: Arc<CancelSignal>) -> Result<Value, ToolFailure> {
        match call {
            ToolCall::ListConnections => Ok(self.connections(self.refresh().await?.as_ref())),
            ToolCall::ListObjects(call) => self.objects(call, &stop).await,
            ToolCall::RunQuery(call) => self.statement(call, false, &stop).await,
            ToolCall::RunChange(call) => self.statement(call, true, &stop).await,
        }
    }
}

pub(crate) struct Parts {
    policy: watch::Receiver<Arc<Policy>>,
    commands: mpsc::Sender<profiles::Command>,
    drivers: HashMap<&'static str, Arc<dyn DatabaseDriver>>,
    events: EventSender,
}

impl Parts {
    pub(crate) fn new(
        policy: watch::Receiver<Arc<Policy>>,
        commands: &mpsc::Sender<profiles::Command>,
        drivers: &HashMap<&'static str, Arc<dyn DatabaseDriver>>,
        events: &EventSender,
    ) -> Self {
        Self {
            policy,
            commands: commands.clone(),
            drivers: drivers.clone(),
            events: events.clone(),
        }
    }
}

impl Service {
    pub(crate) fn start(
        parts: Parts,
        storage: Option<&Path>,
        runtime: &Handle,
        shutdown: watch::Receiver<bool>,
    ) -> Arc<Self> {
        let service = Arc::new(Self {
            policy: parts.policy,
            commands: parts.commands,
            drivers: parts.drivers,
            events: parts.events,
            questions: Questions::default(),
            sessions: Semaphore::new(MAX_SESSIONS),
            history_memory: Arc::default(),
            object_key: uuid::Uuid::new_v4().to_string(),
        });
        if let Some(folder) = storage.and_then(Path::parent) {
            let endpoint = folder.join(ASSISTANT_ENDPOINT_FILE);
            runtime.spawn(service.clone().publish(endpoint, shutdown));
        }
        service
    }

    pub(crate) fn history_memory(&self) -> Arc<AtomicUsize> {
        self.history_memory.clone()
    }

    async fn publish(self: Arc<Self>, endpoint: PathBuf, mut shutdown: watch::Receiver<bool>) {
        let mut policy = self.policy.clone();
        let mut link = None;
        loop {
            let enabled = policy.borrow_and_update().enabled();
            if !enabled {
                link = None;
            } else if link.is_none() {
                match Link::start(&endpoint, self.clone()).await {
                    Ok(started) => link = Some(started),
                    Err(error) => {
                        let error = DriverError::new(
                            ErrorKind::Io,
                            format!("AI assistants cannot connect to ChoscorDB: {error}"),
                        );
                        if self
                            .events
                            .send(Event::Assistant(AssistantNotice::Stopped(error)))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
            tokio::select! {
                changed = policy.changed() => if changed.is_err() { return },
                _ = shutdown.wait_for(|stopping| *stopping) => return,
            }
        }
    }
}

impl Engine {
    pub fn assistant_answer(&self, question: u64, approve: bool) -> Result<(), SubmitError> {
        self.ensure_running()?;
        if self.assistant.questions.answer(question, approve) {
            Ok(())
        } else {
            Err(SubmitError::StaleHandle)
        }
    }
}
