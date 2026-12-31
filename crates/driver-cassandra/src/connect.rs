use crate::{
    frame::{Answer, Cells, Channel, long_text, request, short_text},
    kind::quoted,
    store::{CqlStore, failure},
};
use async_trait::async_trait;
use choscordb_driver_api::{DriverError, ErrorKind, NosqlEngine, Result};
use choscordb_nosql::{Endpoint, Login, Server, WideColumns};
use std::{marker::PhantomData, sync::Arc};

pub trait Flavor: Send + Sync + 'static {
    const ENGINE: NosqlEngine;
}

pub struct Cassandra;
impl Flavor for Cassandra {
    const ENGINE: NosqlEngine = NosqlEngine::Cassandra;
}

pub struct Scylla;
impl Flavor for Scylla {
    const ENGINE: NosqlEngine = NosqlEngine::ScyllaDb;
}

pub struct CqlServer<F> {
    pub(crate) endpoint: Endpoint,
    login: Login,
    flavor: PhantomData<F>,
}

fn startup() -> Vec<u8> {
    let options = [
        ("CQL_VERSION", "3.0.0"),
        ("DRIVER_NAME", "ChoscorDB"),
        ("DRIVER_VERSION", env!("CARGO_PKG_VERSION")),
    ];
    let mut body = (options.len() as u16).to_be_bytes().to_vec();
    for (name, value) in options {
        short_text(name, &mut body);
        short_text(value, &mut body);
    }
    body
}

impl<F: Flavor> CqlServer<F> {
    pub(crate) fn label() -> &'static str {
        F::ENGINE.traits().label
    }

    fn credentials(&self) -> Result<Vec<u8>> {
        let Some(password) = self.login.password.as_ref() else {
            return Err(DriverError::new(
                ErrorKind::Authentication,
                "This server needs a username and a password.",
            ));
        };
        let token = format!("\0{}\0{}", self.login.user, password.expose());
        let mut body = Vec::new();
        long_text(token.as_bytes(), &mut body);
        Ok(body)
    }

    pub(crate) async fn signed_in(&self) -> Result<Channel> {
        let mut channel = Channel::open(&self.endpoint).await?;
        let endpoint = &self.endpoint;
        let (mut answer, _) = channel
            .send(endpoint, (request::STARTUP, &startup()), Cells::Shown)
            .await?;
        if answer == Answer::Authenticate {
            let credentials = self.credentials()?;
            (answer, _) = channel
                .send(
                    endpoint,
                    (request::AUTH_RESPONSE, &credentials),
                    Cells::Shown,
                )
                .await?;
        }
        match answer {
            Answer::Ready | Answer::Signed => Ok(channel),
            Answer::Failure { code, message } => Err(failure(code, message)),
            _ => Err(endpoint.unreadable()),
        }
    }
}

#[async_trait]
impl<F: Flavor> Server for CqlServer<F> {
    const ENGINE: NosqlEngine = F::ENGINE;
    type Store = CqlStore<F>;
    type Family = WideColumns;

    fn new(endpoint: Endpoint, login: Login) -> Self {
        Self {
            endpoint,
            login,
            flavor: PhantomData,
        }
    }

    async fn connect(self: &Arc<Self>) -> Result<CqlStore<F>> {
        let channel = self.signed_in().await?;
        let mut store = CqlStore::new(self.clone(), channel);
        let keyspace = &self.login.database;
        if !keyspace.is_empty() {
            let known = store
                .texts(&format!(
                    "SELECT keyspace_name FROM system_schema.keyspaces WHERE keyspace_name = {}",
                    quoted(keyspace)
                ))
                .await?;
            if known.is_empty() && !keyspace.starts_with("system") {
                return Err(DriverError::new(
                    ErrorKind::InvalidInput,
                    format!("The keyspace {keyspace} does not exist."),
                ));
            }
            store.enter(keyspace).await?;
        }
        Ok(store)
    }
}
