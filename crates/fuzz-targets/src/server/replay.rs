use super::protocol::Account;
use super::wire::Request;
use super::{Conversation, Protocol, Reply};
use crate::driver::{perform, runtime};
use choscordb_driver_api::contain_fault;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

const FUZZ_SILENCE: Duration = Duration::from_millis(60);
const HANG: Duration = Duration::from_secs(10);
const MAX_UNKNOWN_REQUESTS: usize = 8;

struct Script {
    protocol: Protocol,
    replies: Mutex<Vec<Reply>>,
    silence: Duration,
}

impl Script {
    fn next(&self, request: &Request) -> Option<Reply> {
        let mut replies = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
        let position = replies
            .iter()
            .position(|reply| reply.request == request.name)
            .or_else(|| replies.first().map(|_| 0))?;
        Some(replies.remove(position))
    }

    async fn answer(&self, stream: &mut TcpStream, request: &Request) -> io::Result<bool> {
        let reply = self.next(request);
        let known = reply.is_some();
        let packets = reply.map_or_else(|| self.protocol.failure(), |reply| reply.packets);
        let bytes = self.protocol.encode(request, &packets);
        stream.write_all(&bytes).await?;
        Ok(known)
    }

    async fn serve(&self, stream: &mut TcpStream) -> io::Result<()> {
        if self.protocol.greets_first() {
            self.answer(stream, &self.protocol.greeting()).await?;
        }
        let mut first = true;
        let mut unknown = 0;
        while unknown < MAX_UNKNOWN_REQUESTS {
            let request =
                tokio::time::timeout(self.silence, self.protocol.read(stream, first)).await??;
            first = false;
            if request.answered && !self.answer(stream, &request).await? {
                unknown += 1;
            }
        }
        Ok(())
    }
}

async fn listen(listener: TcpListener, script: Arc<Script>) {
    while let Ok((mut stream, _)) = listener.accept().await {
        if stream.set_nodelay(true).is_err() {
            continue;
        }
        let script = script.clone();
        tokio::spawn(async move {
            drop(script.serve(&mut stream).await);
        });
    }
}

pub fn converse(
    protocol: Protocol,
    conversation: Conversation,
    silence: Duration,
) -> io::Result<choscordb_driver_api::Result<()>> {
    let Conversation { operation, replies } = conversation;
    runtime()?.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let account = Account {
            database: "app".into(),
            user: "tester".into(),
            password: None,
        };
        let options = protocol.options(port, &account);
        let script = Arc::new(Script {
            protocol,
            replies: Mutex::new(replies),
            silence,
        });
        let server = tokio::spawn(listen(listener, script));
        let finished = tokio::time::timeout(
            HANG,
            contain_fault(async {
                let mut connection = protocol.driver().connect(options).await?;
                let outcome = perform(&mut *connection, &operation).await;
                drop(connection.close().await);
                outcome
            }),
        )
        .await;
        server.abort();
        finished.map_err(|_| io::Error::other("the driver did not notice a closed connection"))
    })
}

fn replay(protocol: Protocol, data: &[u8]) -> io::Result<()> {
    if let Ok(conversation) = serde_json::from_slice(data) {
        drop(converse(protocol, conversation, FUZZ_SILENCE)?);
    }
    Ok(())
}

pub(crate) fn postgres_server(data: &[u8]) -> io::Result<()> {
    replay(Protocol::Postgres, data)
}

pub(crate) fn mysql_server(data: &[u8]) -> io::Result<()> {
    replay(Protocol::Mysql, data)
}

pub(crate) fn sql_server(data: &[u8]) -> io::Result<()> {
    replay(Protocol::Tds, data)
}
