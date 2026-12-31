use crate::{
    command::{Refusal, refusal},
    key_restore_machine::KeyLedger,
    resp::{Channel, Reply, Request, request},
    show::{show, text},
    transfer::Reading,
};
use async_trait::async_trait;
use choscordb_driver_api::{DatabaseList, DriverError, ErrorKind, NosqlEngine, Result};
use choscordb_nosql::{
    Endpoint, KeyValues, Login, Output, Server, Store,
    error::{invalid, lost},
};
use choscordb_sql_language::{parse_redis, redis_database};
use std::{marker::PhantomData, sync::Arc};

pub(crate) const BAD_PAYLOAD: &str = "DUMP payload version or checksum are wrong";
const CLIENT_NAME: &str = "choscordb";
const DEFAULT_DATABASES: u32 = 16;

pub trait Flavor: Send + Sync + 'static {
    const ENGINE: NosqlEngine;
}

pub struct Redis;
impl Flavor for Redis {
    const ENGINE: NosqlEngine = NosqlEngine::Redis;
}

pub struct Valkey;
impl Flavor for Valkey {
    const ENGINE: NosqlEngine = NosqlEngine::Valkey;
}

pub struct RedisServer<F> {
    endpoint: Endpoint,
    login: Login,
    flavor: PhantomData<F>,
}

struct SignedIn {
    channel: Channel,
    id: i64,
}

pub struct RedisStore<F> {
    server: Arc<RedisServer<F>>,
    channel: Option<Channel>,
    id: i64,
    database: u32,
    queueing: bool,
    pub(crate) reading: Reading,
    pub(crate) ledger: KeyLedger,
}

fn kind(code: &str) -> ErrorKind {
    match code {
        "NOAUTH" | "WRONGPASS" => ErrorKind::Authentication,
        "BUSY" | "LOADING" | "TRYAGAIN" => ErrorKind::ResourceLimit,
        _ => ErrorKind::Query,
    }
}

fn failure(text: &str) -> DriverError {
    let (code, detail) = text.split_once(' ').unwrap_or((text, ""));
    let message = match code {
        "NOAUTH" => "This server needs a password.",
        "MOVED" | "ASK" | "CROSSSLOT" => {
            "This key is on another server of the cluster. Connect to that server to read it."
        }
        "ERR" if !detail.is_empty() => detail,
        _ => text,
    };
    DriverError::new(kind(code), message).with_code(code)
}

pub(crate) fn checked(reply: Reply) -> Result<Reply> {
    match reply {
        Reply::Failure(text) => Err(failure(&text)),
        reply => Ok(reply),
    }
}

fn database(name: &str) -> Result<u32> {
    if name.is_empty() {
        return Ok(0);
    }
    name.parse()
        .ok()
        .or_else(|| redis_database(name))
        .ok_or_else(|| invalid("Enter the number of the database, for example 0."))
}

impl<F: Flavor> RedisServer<F> {
    fn label() -> &'static str {
        F::ENGINE.traits().label
    }

    fn sign_in(&self) -> Option<Request> {
        let password = self.login.password.as_ref()?.expose();
        let user = self.login.user.as_str();
        Some(if user.is_empty() {
            request(["AUTH", password])
        } else {
            request(["AUTH", user, password])
        })
    }

    async fn signed_in(&self) -> Result<SignedIn> {
        let mut channel = Channel::open(&self.endpoint).await?;
        if let Some(sign_in) = self.sign_in() {
            for reply in channel.send(&self.endpoint, &[sign_in]).await? {
                checked(reply).map_err(|error| DriverError {
                    kind: ErrorKind::Authentication,
                    ..error
                })?;
            }
        }
        let greeting = [
            request(["PING"]),
            request(["HELLO", "3"]),
            request(["CLIENT", "SETNAME", CLIENT_NAME]),
            request(["CLIENT", "ID"]),
        ];
        let mut replies = channel.send(&self.endpoint, &greeting).await?.into_iter();
        if let Some(ping) = replies.next() {
            checked(ping)?;
        }
        match replies.next_back().map(checked) {
            Some(Ok(Reply::Integer(id))) => Ok(SignedIn { channel, id }),
            Some(Err(error)) => Err(error),
            _ => Err(self.endpoint.unreadable()),
        }
    }
}

impl<F: Flavor> RedisStore<F> {
    pub(crate) fn unreadable(&self) -> DriverError {
        self.server.endpoint.unreadable()
    }

    pub(crate) async fn send(&mut self, requests: &[Request]) -> Result<Vec<Reply>> {
        let server = self.server.clone();
        let channel = self
            .channel
            .as_mut()
            .ok_or_else(|| lost(RedisServer::<F>::label()))?;
        let replies = channel.send(&server.endpoint, requests).await;
        if replies.is_err() {
            self.channel = None;
        }
        replies
    }

    pub(crate) async fn ask(&mut self, request: Request) -> Result<Reply> {
        match self.send(&[request]).await?.pop() {
            Some(reply) => checked(reply),
            None => Err(self.unreadable()),
        }
    }

    pub(crate) async fn all(&mut self, requests: &[Request]) -> Result<Vec<Reply>> {
        self.send(requests)
            .await?
            .into_iter()
            .map(checked)
            .collect()
    }

    pub(crate) fn current(&self) -> String {
        format!("db{}", self.database)
    }

    async fn select(&mut self, database: u32) -> Result<()> {
        self.ask(request(["SELECT", &database.to_string()])).await?;
        Ok(())
    }

    pub(crate) async fn enter(&mut self, name: &str) -> Result<u32> {
        if self.queueing {
            return Err(DriverError::new(
                ErrorKind::Query,
                "A MULTI block is open on this connection. Run EXEC or DISCARD first.",
            ));
        }
        let database = database(name)?;
        let before = self.database;
        if database != before {
            self.select(database).await?;
        }
        Ok(before)
    }

    pub(crate) async fn leave(&mut self, name: &str, before: u32) -> Result<()> {
        if self.channel.is_some() && database(name)? != before {
            self.select(before).await?;
        }
        Ok(())
    }

    fn follow(&mut self, command: &Request, name: &str) {
        match name {
            "MULTI" => self.queueing = true,
            "EXEC" | "DISCARD" => self.queueing = false,
            "SELECT" if !self.queueing => {
                let chosen = command
                    .get(1)
                    .and_then(|number| std::str::from_utf8(number).ok()?.parse().ok());
                self.database = chosen.unwrap_or(self.database);
            }
            _ => {}
        }
    }

    async fn database_count(&mut self) -> Result<u32> {
        match self.ask(request(["CONFIG", "GET", "databases"])).await {
            Ok(Reply::Map(pairs)) => Ok(pairs
                .first()
                .and_then(|(_, count)| text(count).parse().ok())
                .unwrap_or(DEFAULT_DATABASES)),
            Ok(Reply::List(pair)) => Ok(pair
                .get(1)
                .and_then(|count| text(count).parse().ok())
                .unwrap_or(DEFAULT_DATABASES)),
            Ok(_) => Err(self.unreadable()),
            Err(error) if error.kind == ErrorKind::Query => Ok(DEFAULT_DATABASES),
            Err(error) => Err(error),
        }
    }

    async fn write_checked(&mut self, command: Request) -> Result<u64> {
        let words: Vec<_> = command.iter().map(Vec::as_slice).collect();
        let [b"SET", key, value, b"IFEQ", before, life @ ..] = words.as_slice() else {
            return changed(self.ask(command).await?);
        };
        self.ask(request(["WATCH".as_bytes(), key])).await?;
        let kept = self.ask(request(["GET".as_bytes(), key])).await?;
        if kept != Reply::Text(before.to_vec()) {
            self.ask(request(["UNWATCH"])).await?;
            return Ok(0);
        }
        let mut set: Request = request(["SET".as_bytes(), key, value]);
        set.extend(life.iter().map(|word| word.to_vec()));
        let replies = self
            .all(&[request(["MULTI"]), set, request(["EXEC"])])
            .await?;
        match replies.last() {
            Some(Reply::Null) => Ok(0),
            Some(Reply::List(done)) => match done.first() {
                Some(Reply::Status(_)) => Ok(1),
                Some(Reply::Failure(text)) => Err(failure(text)),
                _ => Err(self.unreadable()),
            },
            _ => Err(self.unreadable()),
        }
    }
}

fn changed(reply: Reply) -> Result<u64> {
    match reply {
        Reply::Status(_) => Ok(1),
        Reply::Bool(done) => Ok(u64::from(done)),
        Reply::Integer(count) => Ok(u64::try_from(count).unwrap_or_default()),
        _ => Ok(0),
    }
}

pub(crate) fn command(statement: &str) -> Result<Request> {
    parse_redis(statement).map_err(|error| DriverError::new(ErrorKind::Query, error.message))
}

fn name(command: &Request) -> String {
    command.first().map_or_else(String::new, |name| {
        String::from_utf8_lossy(name).to_ascii_uppercase()
    })
}

#[async_trait]
impl<F: Flavor> Server for RedisServer<F> {
    const ENGINE: NosqlEngine = F::ENGINE;
    type Store = RedisStore<F>;
    type Family = KeyValues;
    const PLAIN_GREETING: &'static [u8] = b"PING\r\n";

    fn new(endpoint: Endpoint, login: Login) -> Self {
        Self {
            endpoint,
            login,
            flavor: PhantomData,
        }
    }

    async fn connect(self: &Arc<Self>) -> Result<RedisStore<F>> {
        let chosen = database(&self.login.database)?;
        let SignedIn { channel, id } = self.signed_in().await?;
        let mut store = RedisStore {
            server: self.clone(),
            channel: Some(channel),
            id,
            database: chosen,
            queueing: false,
            reading: Reading::default(),
            ledger: KeyLedger::default(),
        };
        if chosen != 0 {
            store.select(chosen).await?;
        }
        Ok(store)
    }
}

#[async_trait]
impl<F: Flavor> Store for RedisStore<F> {
    fn is_lost(&self) -> bool {
        self.channel.is_none()
    }

    async fn stop(&mut self) -> Result<()> {
        self.channel = None;
        self.queueing = false;
        let interrupted = self.id;
        let SignedIn { channel, id } = self.server.signed_in().await?;
        self.channel = Some(channel);
        self.id = id;
        let kill = request(["CLIENT", "KILL", "ID", &interrupted.to_string()]);
        self.ask(kill).await?;
        if self.database != 0 {
            self.select(self.database).await?;
        }
        Ok(())
    }

    async fn ping(&mut self) -> Result<()> {
        if self.queueing {
            return Ok(());
        }
        self.ask(request(["PING"])).await.map(drop)
    }

    async fn databases(&mut self) -> Result<DatabaseList> {
        let count = self.database_count().await?;
        let names = (0..count).map(|index| format!("db{index}")).collect();
        choscordb_driver_api::named_database_list(names, format!("db{}", self.database))
    }

    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        let command = command(statement)?;
        let name = name(&command);
        if let Some(Refusal(reason)) = refusal(&name, &command) {
            return Err(choscordb_nosql::error::unsupported(reason));
        }
        let reply = self.ask(command.clone()).await?;
        self.follow(&command, &name);
        let shown = show(&name, &command, reply);
        output.table(shown.columns, shown.rows).await?;
        if let Some(cursor) = shown.next {
            output.warn(format!(
                "More items follow. Run the command again with cursor {cursor}."
            ))?;
        }
        Ok(())
    }

    async fn write(&mut self, statement: &str) -> Result<u64> {
        let (target, statement) = match statement.split_once('\n') {
            Some((select, rest)) if select.starts_with("SELECT ") => {
                (select.trim_start_matches("SELECT ").to_owned(), rest)
            }
            _ => (self.database.to_string(), statement),
        };
        let command = command(statement)?;
        let before = self.enter(&target).await?;
        let written = self.write_checked(command).await;
        self.leave(&target, before).await?;
        written
    }
}
