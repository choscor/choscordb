use crate::error::{
    INVALID_SESSION_TIMEOUT, NOTHING_TO_KILL, SESSION_NOT_FOUND, cancelled, closed, has_code,
    session_ended, timed_out,
};
use crate::http::{Channel, Endpoint, ROWS_FORMAT, Reply};
use crate::object::quote;
use crate::value::fields;
use bytes::Bytes;
use choscordb_driver_api::{
    CancelSignal, DriverError, ErrorKind, MAX_CATALOG_OBJECTS, Result, ResultSpool, catalog_limit,
};
use choscordb_sql_language::{SqlDialect, leading_word, reads_only};
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::oneshot, time::Instant};

const SESSION_SECONDS: &str = "3600";
const STOP_WAIT: Duration = Duration::from_secs(5);
const REACH_WAIT: Duration = Duration::from_secs(2);

pub(crate) type Texts = Vec<Option<String>>;

#[derive(Default)]
struct ServerSession {
    id: String,
    database: String,
    opened: bool,
    changed: bool,
    default_timeout: bool,
}

pub(crate) struct Client {
    endpoint: Arc<Endpoint>,
    channel: Option<Channel>,
    session: Option<ServerSession>,
    running: Option<String>,
    unsettled: Option<String>,
    closed: bool,
}

fn changes_session(sql: &str) -> bool {
    match leading_word(sql, SqlDialect::ClickHouse).as_deref() {
        Some("SET" | "USE") => true,
        Some("CREATE") => sql
            .split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("TEMPORARY")),
        _ => false,
    }
}

impl Client {
    pub(crate) fn detached(endpoint: Arc<Endpoint>) -> Self {
        Self {
            endpoint,
            channel: None,
            session: None,
            running: None,
            unsettled: None,
            closed: false,
        }
    }

    pub(crate) fn with_session(endpoint: Arc<Endpoint>, database: &str) -> Self {
        Self {
            session: Some(ServerSession {
                id: uuid::Uuid::new_v4().to_string(),
                database: database.into(),
                ..Default::default()
            }),
            ..Self::detached(endpoint)
        }
    }

    fn parameters(&self, id: &str, wait: bool) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query
            .append_pair("query_id", id)
            .append_pair("default_format", ROWS_FORMAT);
        if wait {
            query.append_pair("wait_end_of_query", "1");
        }
        if let Some(session) = &self.session {
            query.append_pair("session_id", &session.id);
            if !session.default_timeout {
                query.append_pair("session_timeout", SESSION_SECONDS);
            }
            if session.opened {
                query.append_pair("session_check", "1");
            }
        }
        query.finish()
    }

    fn opening_statement(&self) -> Option<Bytes> {
        let session = self.session.as_ref()?;
        let needed = !session.opened && !session.database.is_empty();
        needed.then(|| format!("USE {}", quote(&session.database)).into())
    }

    pub(crate) async fn send(&mut self, sql: impl Into<String>) -> Result<Reply> {
        if self.closed {
            return Err(closed());
        }
        let sql = sql.into();
        let wait = !reads_only(&sql, SqlDialect::ClickHouse);
        let changes = changes_session(&sql);
        let sql = Bytes::from(sql);
        if let Some(id) = self.unsettled.take() {
            self.kill(id).await?;
        }
        loop {
            let id = uuid::Uuid::new_v4().to_string();
            let query = self.parameters(&id, wait);
            let opening = self.opening_statement();
            self.running = Some(id);
            let reply = self
                .endpoint
                .post(
                    &mut self.channel,
                    &query,
                    opening.clone().unwrap_or_else(|| sql.clone()),
                )
                .await;
            let error = match reply {
                Ok(mut reply) => {
                    if let Some(session) = &mut self.session {
                        session.opened = true;
                        session.changed |= changes && opening.is_none();
                    }
                    if opening.is_some() {
                        reply.finish().await?;
                        self.settled();
                        continue;
                    }
                    return Ok(reply);
                }
                Err(error) => error,
            };
            self.running = None;
            self.channel = None;
            let Some(session) = &mut self.session else {
                return Err(error);
            };
            if has_code(&error, SESSION_NOT_FOUND) && session.opened {
                if session.changed {
                    self.closed = true;
                    return Err(session_ended());
                }
                session.opened = false;
            } else if has_code(&error, INVALID_SESSION_TIMEOUT) && !session.default_timeout {
                session.default_timeout = true;
            } else {
                return Err(error);
            }
        }
    }

    pub(crate) fn settled(&mut self) {
        self.running = None;
    }

    pub(crate) fn abandon(&mut self) {
        self.channel = None;
        self.unsettled = self.running.take();
    }

    pub(crate) async fn run(&mut self, sql: impl Into<String>) -> Result<Reply> {
        let mut reply = self.send(sql).await?;
        reply.finish().await?;
        self.settled();
        Ok(reply)
    }

    pub(crate) async fn rows(&mut self, sql: impl Into<String>) -> Result<Vec<Texts>> {
        let mut reply = self.send(sql).await?;
        let mut rows = Vec::new();
        for _ in 0..2 {
            reply.line().await?;
        }
        while let Some(line) = reply.line().await? {
            if rows.len() > MAX_CATALOG_OBJECTS * 2 {
                self.abandon();
                return Err(catalog_limit());
            }
            rows.push(
                fields(&line)
                    .map(|field| field.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
                    .collect(),
            );
        }
        self.settled();
        Ok(rows)
    }

    pub(crate) async fn first(&mut self, sql: impl Into<String>) -> Result<Option<Texts>> {
        Ok(self.rows(sql).await?.into_iter().next())
    }

    async fn stop(&mut self, interrupt: DriverError) -> DriverError {
        self.channel = None;
        let Some(id) = self.running.take() else {
            return interrupt;
        };
        match self.kill_while_reachable(id.clone()).await {
            Ok(()) => interrupt,
            Err(error) => {
                self.closed = error.kind == ErrorKind::Disconnected;
                self.unsettled = Some(id);
                DriverError::new(
                    interrupt.kind,
                    format!(
                        "{}. The server did not confirm the stop, so the statement can still run there.",
                        interrupt.message
                    ),
                )
            }
        }
    }

    async fn kill_while_reachable(&self, id: String) -> Result<()> {
        let mut kill = std::pin::pin!(self.kill(id));
        tokio::select! {
            biased;
            result = &mut kill => match result {
                Err(error) if error.kind == ErrorKind::Connection => Err(closed()),
                result => result,
            },
            reached = self.reaches_server() => {
                if reached { kill.await } else { Err(closed()) }
            }
        }
    }

    async fn reaches_server(&self) -> bool {
        let mut channel = None;
        let probe = self.endpoint.post(&mut channel, "", "SELECT 1".into());
        matches!(tokio::time::timeout(REACH_WAIT, probe).await, Ok(Ok(_)))
    }

    async fn kill(&self, id: String) -> Result<()> {
        let sql = format!("KILL QUERY WHERE query_id = '{id}' SYNC");
        let kill = async {
            let mut channel = None;
            let mut reply = self.endpoint.post(&mut channel, "", sql.into()).await?;
            reply.finish().await
        };
        match tokio::time::timeout(STOP_WAIT, kill).await {
            Ok(Err(error)) if has_code(&error, NOTHING_TO_KILL) => Ok(()),
            Ok(result) => result,
            Err(_) => Err(timed_out()),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Guard {
    pub(crate) cancel: Arc<CancelSignal>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) results: Option<Arc<ResultSpool>>,
}

impl Guard {
    pub(crate) fn none() -> Self {
        Self::cancelled_by(CancelSignal::new())
    }
    pub(crate) fn cancelled_by(cancel: Arc<CancelSignal>) -> Self {
        Self {
            cancel,
            deadline: None,
            results: None,
        }
    }
    pub(crate) fn within(duration: Duration) -> Self {
        Self {
            deadline: Some(Instant::now() + duration),
            ..Self::none()
        }
    }
}

async fn expired(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

pub(crate) type Work<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
pub(crate) type Job<T> = Box<dyn for<'a> FnOnce(&'a mut Client) -> Work<'a, T> + Send>;

async fn supervised<T>(client: &mut Client, guard: &Guard, job: Job<T>) -> Result<T> {
    let interrupt = tokio::select! {
        biased;
        () = guard.cancel.wait() => cancelled(),
        () = expired(guard.deadline) => timed_out(),
        done = job(client) => {
            if done.is_err() {
                client.abandon();
            }
            return done;
        }
    };
    if let Some(results) = &guard.results {
        results.lock()?.interrupt(interrupt.clone());
        results.notify();
    }
    Err(client.stop(interrupt).await)
}

struct CancelOnDrop(Option<Arc<CancelSignal>>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(cancel) = &self.0 {
            cancel.request();
        }
    }
}

pub(crate) struct Session {
    client: Arc<tokio::sync::Mutex<Client>>,
    active: Mutex<Option<Arc<CancelSignal>>>,
}

impl Session {
    pub(crate) fn new(client: Client) -> Arc<Self> {
        Arc::new(Self {
            client: Arc::new(tokio::sync::Mutex::new(client)),
            active: Mutex::new(None),
        })
    }

    pub(crate) async fn start<T: Send + 'static>(
        &self,
        guard: Guard,
        job: Job<T>,
    ) -> Result<oneshot::Receiver<Result<T>>> {
        let mut client = self.client.clone().lock_owned().await;
        if client.closed {
            return Err(closed());
        }
        if let Ok(mut active) = self.active.lock() {
            *active = Some(guard.cancel.clone());
        }
        let (send, outcome) = oneshot::channel();
        tokio::spawn(async move {
            let result = supervised(&mut client, &guard, job).await;
            if let Some(results) = &guard.results {
                if let Ok(mut state) = results.lock() {
                    state.finish(result.as_ref().err().cloned());
                }
                results.notify();
            }
            drop(client);
            drop(send.send(result));
        });
        Ok(outcome)
    }

    pub(crate) async fn call<T: Send + 'static>(&self, guard: Guard, job: Job<T>) -> Result<T> {
        let mut abandoned = CancelOnDrop(Some(guard.cancel.clone()));
        let result = self.start(guard, job).await?.await.map_err(|_| {
            DriverError::new(
                ErrorKind::Internal,
                "The ClickHouse worker stopped unexpectedly",
            )
        })?;
        abandoned.0 = None;
        result
    }

    pub(crate) fn request_stop(&self) {
        if let Ok(active) = self.active.lock()
            && let Some(cancel) = active.as_ref()
        {
            cancel.request();
        }
    }

    pub(crate) async fn ensure_open(&self) -> Result<()> {
        if self.client.lock().await.closed {
            return Err(closed());
        }
        Ok(())
    }

    pub(crate) async fn close(&self) {
        self.request_stop();
        let mut client = self.client.lock().await;
        client.closed = true;
        client.channel = None;
    }
}
