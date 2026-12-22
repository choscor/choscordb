use super::protocol::Account;
use super::wire::{Request, packets};
use super::{Conversation, Operation, Protocol, Reply};
use crate::driver::{perform, runtime};
use choscordb_driver_api::{Connection, ObjectId, ObjectKind, SchemaObject};
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const SILENCE: Duration = Duration::from_millis(80);
const SLOWEST_ANSWER: Duration = Duration::from_secs(20);
const MAX_VISITS: usize = 400;

type Replies = Arc<Mutex<Vec<Reply>>>;

async fn answer(upstream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    let mut patience = SLOWEST_ANSWER;
    let mut buffer = vec![0; 64 * 1024];
    while let Ok(count) = tokio::time::timeout(patience, upstream.read(&mut buffer)).await {
        let count = count?;
        if count == 0 {
            break;
        }
        raw.extend(buffer.iter().take(count));
        patience = SILENCE;
    }
    Ok(raw)
}

async fn relay(
    protocol: Protocol,
    client: &mut TcpStream,
    server: u16,
    replies: &Replies,
) -> io::Result<()> {
    let mut upstream = TcpStream::connect(("127.0.0.1", server)).await?;
    let mut request: Option<Request> = protocol.greets_first().then(|| protocol.greeting());
    let mut first = true;
    loop {
        let current = match request.take() {
            Some(greeting) => greeting,
            None => {
                let next = protocol.read(client, first).await?;
                first = false;
                upstream.write_all(&next.raw).await?;
                next
            }
        };
        if !current.answered {
            continue;
        }
        let raw = answer(&mut upstream).await?;
        client.write_all(&raw).await?;
        replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Reply {
                request: current.name,
                packets: packets(protocol, &raw),
            });
    }
}

async fn relays(protocol: Protocol, listener: TcpListener, server: u16, replies: Replies) {
    while let Ok((mut client, _)) = listener.accept().await {
        let replies = replies.clone();
        tokio::spawn(async move {
            drop(relay(protocol, &mut client, server, &replies).await);
        });
    }
}

fn operations(object: &SchemaObject) -> Vec<(&'static str, Operation)> {
    let id = object.id.0.clone();
    let mut found = vec![("ddl", Operation::Ddl(id.clone()))];
    if object.has_children {
        found.push(("children", Operation::Children(Some(id.clone()))));
    }
    if matches!(object.kind, ObjectKind::Table | ObjectKind::View) {
        let sql = format!("SELECT * FROM {}", object.qualified_name);
        let columns = vec!["id".to_owned(), "name".to_owned()];
        found.extend([
            ("graph", Operation::Graph(id.clone())),
            ("target", Operation::EditTarget(id.clone())),
            ("open", Operation::Open(id.clone())),
            ("query", Operation::Query(sql.clone())),
            ("plan", Operation::Plan(sql.clone())),
            (
                "edit",
                Operation::EditQuery {
                    sql: sql.clone(),
                    columns: columns.clone(),
                },
            ),
            (
                "cells",
                Operation::Cells {
                    object: id,
                    sql,
                    columns,
                },
            ),
        ]);
    }
    found
}

async fn plan(connection: &mut dyn Connection, schema: &str) -> BTreeMap<String, Operation> {
    let mut planned = BTreeMap::from([
        ("databases".to_owned(), Operation::Databases),
        ("children_root".to_owned(), Operation::Children(None)),
    ]);
    let mut parents: Vec<Option<ObjectId>> = vec![None];
    let mut visits = 0;
    while let Some(parent) = parents.pop() {
        for object in connection.load_metadata(parent).await.unwrap_or_default() {
            visits += 1;
            if visits > MAX_VISITS {
                return planned;
            }
            if object.kind == ObjectKind::Schema && object.name != schema {
                continue;
            }
            for (name, operation) in operations(&object) {
                let kind = format!("{:?}", object.kind).to_lowercase();
                planned
                    .entry(format!(
                        "{name}_{kind}_{}",
                        object.name.to_lowercase().replace(' ', "_")
                    ))
                    .or_insert(operation);
            }
            if object.has_children {
                parents.push(Some(object.id));
            }
        }
    }
    planned
}

pub fn record(
    protocol: Protocol,
    server: u16,
    account: &Account,
    schema: &str,
) -> Result<BTreeMap<String, Conversation>, Box<dyn std::error::Error>> {
    runtime()?.block_on(async {
        let driver = protocol.driver();
        let mut connection = driver
            .connect(protocol.options(server, account))
            .await
            .map_err(|error| error.message)?;
        let planned = plan(&mut *connection, schema).await;
        drop(connection.close().await);
        let mut recorded = BTreeMap::new();
        for (name, operation) in planned {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let port = listener.local_addr()?.port();
            let replies = Replies::default();
            let relay = tokio::spawn(relays(protocol, listener, server, replies.clone()));
            let mut connection = driver
                .connect(protocol.options(port, account))
                .await
                .map_err(|error| error.message)?;
            drop(perform(&mut *connection, &operation).await);
            relay.abort();
            let replies = replies
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            recorded.insert(name, Conversation { operation, replies });
        }
        Ok(recorded)
    })
}
