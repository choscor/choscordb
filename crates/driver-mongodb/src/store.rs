use crate::{
    command::count,
    error::{COMMAND_NOT_FOUND, NAME, flag, has_code, whole},
    plan,
    scram::{Mechanism, Scram},
    statement::{Answer, Step, compile, show},
    transfer::Reading,
    wire::{self, Channel},
};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use bson::{Binary, Bson, Document, doc, spec::BinarySubtype};
use choscordb_driver_api::{
    CancelRepeat, DatabaseList, DriverError, ErrorKind, NosqlEngine, Result, Row,
    named_database_list,
};
use choscordb_nosql::{
    Documents, Endpoint, Login, Output, Server, Store,
    error::{invalid, lost, unreadable},
};
use choscordb_sql_language::{MongoStatement, parse_mongo};
use std::sync::Arc;

const DEFAULT_DATABASE: &str = "test";
const ADMIN: &str = "admin";
const SYSTEM_DATABASES: [&str; 3] = [ADMIN, "config", "local"];
const NONCE_BYTES: usize = 24;

pub struct MongoServer {
    pub(crate) endpoint: Endpoint,
    pub(crate) login: Login,
}

pub struct MongoStore {
    pub(crate) server: Arc<MongoServer>,
    channel: Option<Channel>,
    connection: Option<i64>,
    pub(crate) database: String,
    pub(crate) reading: Reading,
}

struct SignedIn {
    channel: Channel,
    connection: Option<i64>,
}

fn client() -> Document {
    doc! {
        "driver": { "name": "choscordb", "version": env!("CARGO_PKG_VERSION") },
        "os": { "type": std::env::consts::OS },
    }
}

fn payload(text: &str) -> Bson {
    Bson::Binary(Binary {
        subtype: BinarySubtype::Generic,
        bytes: text.as_bytes().to_vec(),
    })
}

fn answer(reply: &Document) -> Result<String> {
    reply
        .get_binary_generic("payload")
        .ok()
        .and_then(|bytes| String::from_utf8(bytes.clone()).ok())
        .ok_or_else(|| unreadable(NAME))
}

fn nonce() -> Result<String> {
    let mut bytes = Vec::with_capacity(NONCE_BYTES + 16);
    while bytes.len() < NONCE_BYTES {
        bytes.extend_from_slice(&bson::Uuid::new().bytes());
    }
    Ok(STANDARD.encode(bytes))
}

impl MongoServer {
    async fn ask(
        &self,
        channel: &mut Channel,
        database: &str,
        mut command: Document,
    ) -> Result<Document> {
        command.insert("$db", database);
        match channel.send(&self.endpoint, &command).await? {
            wire::Answer::Reply(reply) => reply,
            wire::Answer::Broken(error) => Err(error),
        }
    }

    async fn hello(&self, channel: &mut Channel, source: &str) -> Result<Document> {
        let mut greeting = doc! { "helloOk": true };
        if source == ADMIN {
            greeting.insert("client", client());
        }
        if !self.login.user.is_empty() {
            greeting.insert(
                "saslSupportedMechs",
                format!("{source}.{}", self.login.user),
            );
        }
        let named = |name: &str| {
            let mut command = doc! { name: 1 };
            command.extend(greeting.clone());
            command
        };
        match self.ask(channel, ADMIN, named("hello")).await {
            Err(error) if has_code(&error, COMMAND_NOT_FOUND) => {
                self.ask(channel, ADMIN, named("isMaster")).await
            }
            reply => reply,
        }
    }

    fn sources(&self) -> Vec<&str> {
        let mut sources = vec![ADMIN];
        let database = self.login.database.as_str();
        if !self.login.user.is_empty() && !database.is_empty() && database != ADMIN {
            sources.push(database);
        }
        sources
    }

    async fn sign_in(
        &self,
        channel: &mut Channel,
        source: &str,
        mechanism: Mechanism,
    ) -> Result<()> {
        let password = self
            .login
            .password
            .as_ref()
            .map_or("", |text| text.expose());
        let scram = Scram::new(mechanism, &self.login.user, password, nonce()?)?;
        let start = doc! {
            "saslStart": 1, "mechanism": mechanism.name(), "payload": payload(&scram.first()),
            "options": { "skipEmptyExchange": true },
        };
        let reply = self.ask(channel, source, start).await?;
        let text = answer(&reply)?;
        let (scram, proof) = tokio::task::spawn_blocking(move || {
            let proof = scram.proof(&text);
            (scram, proof)
        })
        .await
        .map_err(|_| DriverError::new(ErrorKind::Internal, "The sign-in stopped unexpectedly."))?;
        drop(scram);
        let proof = proof?;
        let next = |text: &str| {
            doc! {
                "saslContinue": 1, "payload": payload(text),
                "conversationId": reply.get("conversationId").cloned().unwrap_or(Bson::Int32(1)),
            }
        };
        let mut finished = self.ask(channel, source, next(&proof.message)).await?;
        proof.verify(&answer(&finished)?)?;
        if !flag(&finished, "done") {
            finished = self.ask(channel, source, next("")).await?;
        }
        if !flag(&finished, "done") {
            return Err(unreadable(NAME));
        }
        Ok(())
    }

    async fn signed_in(&self) -> Result<SignedIn> {
        let mut channel = Channel::open(&self.endpoint).await?;
        let mut greeting = Document::new();
        let mut chosen = ADMIN;
        for source in self.sources() {
            let reply = self.hello(&mut channel, source).await?;
            let known = reply.contains_key("saslSupportedMechs");
            if known || greeting.is_empty() {
                (greeting, chosen) = (reply, source);
            }
            if known {
                break;
            }
        }
        if !self.login.user.is_empty() {
            let modern = greeting
                .get_array("saslSupportedMechs")
                .is_ok_and(|names| names.contains(&Mechanism::Sha256.name().into()));
            let mechanism = if modern {
                Mechanism::Sha256
            } else {
                Mechanism::Sha1
            };
            self.sign_in(&mut channel, chosen, mechanism).await?;
        }
        Ok(SignedIn {
            channel,
            connection: whole(greeting.get("connectionId")),
        })
    }
}

impl MongoStore {
    pub(crate) async fn channel(&mut self) -> Result<&mut Channel> {
        self.channel.as_mut().ok_or_else(|| lost(NAME))
    }

    pub(crate) fn drop_channel(&mut self) {
        self.channel = None;
    }

    async fn operations(&mut self, connection: i64) -> Result<Vec<Bson>> {
        let base = doc! { "currentOp": 1, "connectionId": connection };
        let mut own = base.clone();
        own.insert("$ownOps", true);
        let mut reply = match self.command(ADMIN, own).await {
            Ok(reply) => reply,
            Err(error) if error.kind == ErrorKind::Query => self.command(ADMIN, base).await?,
            Err(error) => return Err(error),
        };
        match reply.remove("inprog") {
            Some(Bson::Array(running)) => Ok(running
                .into_iter()
                .filter_map(|operation| match operation {
                    Bson::Document(mut operation) => operation.remove("opid"),
                    _ => None,
                })
                .collect()),
            _ => Err(unreadable(NAME)),
        }
    }

    async fn stop_operations(&mut self, connection: i64) -> Result<()> {
        let mut pause = CancelRepeat::default();
        loop {
            let running = self.operations(connection).await?;
            if running.is_empty() {
                return Ok(());
            }
            for operation in running {
                self.command(ADMIN, doc! { "killOp": 1, "op": operation })
                    .await?;
            }
            pause.wait(std::future::pending::<()>()).await;
        }
    }
}

#[async_trait]
impl Server for MongoServer {
    const ENGINE: NosqlEngine = NosqlEngine::MongoDb;
    type Store = MongoStore;
    type Family = Documents;
    const EXPLAINS: bool = true;

    fn new(endpoint: Endpoint, login: Login) -> Self {
        Self { endpoint, login }
    }

    async fn connect(self: &Arc<Self>) -> Result<MongoStore> {
        let SignedIn {
            channel,
            connection,
        } = self.signed_in().await?;
        let database = Some(self.login.database.as_str())
            .filter(|database| !database.is_empty())
            .unwrap_or(DEFAULT_DATABASE);
        let mut store = MongoStore {
            server: self.clone(),
            channel: Some(channel),
            connection,
            database: database.to_owned(),
            reading: None,
        };
        if self.login.user.is_empty() {
            let probe =
                doc! { "listCollections": 1, "nameOnly": true, "cursor": { "batchSize": 0 } };
            let reply = store.batch(database, probe).await?;
            store.close_cursor(reply.next).await?;
        }
        Ok(store)
    }
}

#[async_trait]
impl Store for MongoStore {
    fn is_lost(&self) -> bool {
        self.channel.is_none()
    }

    async fn stop(&mut self) -> Result<()> {
        self.channel = None;
        let interrupted = self.connection.take();
        let SignedIn {
            channel,
            connection,
        } = self.server.signed_in().await?;
        self.channel = Some(channel);
        self.connection = connection;
        match interrupted {
            Some(interrupted) => self.stop_operations(interrupted).await,
            None => Err(unreadable(NAME)),
        }
    }

    async fn ping(&mut self) -> Result<()> {
        self.command(ADMIN, doc! { "ping": 1 }).await.map(drop)
    }

    async fn databases(&mut self) -> Result<DatabaseList> {
        let command = doc! { "listDatabases": 1, "nameOnly": true, "authorizedDatabases": true };
        let mut reply = self.command(ADMIN, command).await?;
        let Some(Bson::Array(databases)) = reply.remove("databases") else {
            return Err(unreadable(NAME));
        };
        let mut names = databases
            .iter()
            .map(|database| {
                database
                    .as_document()
                    .and_then(|database| database.get_str("name").ok())
                    .map(str::to_owned)
                    .ok_or_else(|| unreadable(NAME))
            })
            .collect::<Result<Vec<_>>>()?;
        if !names.contains(&self.database) {
            names.push(self.database.clone());
        }
        names.sort_by_key(|name| (SYSTEM_DATABASES.contains(&name.as_str()), name.clone()));
        named_database_list(names, self.database.clone())
    }

    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        let step = match parse(statement)? {
            MongoStatement::Use(database) => {
                self.database = database;
                return Ok(());
            }
            MongoStatement::Show(subject) => show(&subject)?,
            MongoStatement::Command(command) => compile(&command, &self.database)?,
        };
        self.perform(step, output).await
    }

    async fn plan(&mut self, statement: &str) -> Result<Option<Vec<Row>>> {
        let MongoStatement::Command(command) = parse(statement)? else {
            return Err(invalid(plan::NOT_A_QUERY));
        };
        let step = compile(&command, &self.database)?;
        let database = step.database.unwrap_or_else(|| self.database.clone());
        let reply = self
            .command(&database, plan::request(step.command)?)
            .await?;
        plan::rows(&reply).map(Some)
    }

    async fn write(&mut self, statement: &str) -> Result<u64> {
        let MongoStatement::Command(command) = parse(statement)? else {
            return Err(not_a_change());
        };
        let Step {
            database,
            command,
            answer: Answer::Changed,
        } = compile(&command, &self.database)?
        else {
            return Err(not_a_change());
        };
        let database = database.unwrap_or_else(|| self.database.clone());
        let reply = self.command(&database, command).await?;
        Ok(count(&reply, "n"))
    }
}

fn not_a_change() -> DriverError {
    invalid("This statement does not change documents.")
}

pub(crate) fn parse(statement: &str) -> Result<MongoStatement> {
    parse_mongo(statement).map_err(|error| {
        let before = statement.get(..error.offset).unwrap_or(statement);
        let line = before.matches('\n').count() + 1;
        let column = before.chars().rev().take_while(|c| *c != '\n').count() + 1;
        DriverError::new(
            ErrorKind::Query,
            format!("Line {line}, column {column}: {}", error.message),
        )
    })
}
