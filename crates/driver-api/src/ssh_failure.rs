use crate::{DriverError, ErrorKind, Result, ServerAddress, ServerRoute};
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::ChildStderr, task::JoinHandle};

const KEPT_BYTES: usize = 8 * 1024;
const READ_LIMIT: Duration = Duration::from_millis(500);

const CHANGED_KEY: &str = "REMOTE HOST IDENTIFICATION HAS CHANGED";
const REVOKED_KEY: &str = "REVOKED HOST KEY";
const UNKNOWN_KEY: &str = "Host key verification failed";
const SIGN_IN: [&str; 2] = ["Permission denied", "Too many authentication failures"];

const CHANNEL_REFUSED: &str = "open failed";
const FORWARDING_FORBIDDEN: &str = "administratively prohibited";

struct Session {
    diagnostics: Diagnostics,
    host: String,
    port: u16,
}

tokio::task_local! {
    static SESSIONS: Mutex<Vec<Session>>;
}

pub(crate) fn follow_session(stream: ChildStderr, host: &str, port: u16) {
    let session = Session {
        diagnostics: Diagnostics::follow(stream),
        host: host.to_owned(),
        port,
    };
    SESSIONS
        .try_with(|sessions| {
            if let Ok(mut sessions) = sessions.lock() {
                sessions.push(session);
            }
        })
        .unwrap_or_default();
}

pub async fn with_ssh_reason<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    SESSIONS
        .scope(Mutex::default(), async {
            let error = match work.await {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };
            if !matches!(
                error.kind,
                ErrorKind::Connection
                    | ErrorKind::Disconnected
                    | ErrorKind::Io
                    | ErrorKind::Timeout
            ) {
                return Err(error);
            }
            let sessions = SESSIONS.with(|sessions| {
                sessions
                    .lock()
                    .map(|mut sessions| std::mem::take(&mut *sessions))
                    .unwrap_or_default()
            });
            for session in sessions {
                if let Some(reason) = session
                    .diagnostics
                    .explain(&session.host, session.port)
                    .await
                {
                    return Err(reason);
                }
            }
            Err(error)
        })
        .await
}

pub(crate) struct Diagnostics {
    kept: Arc<Mutex<Vec<u8>>>,
    reading: JoinHandle<()>,
}

impl Diagnostics {
    pub(crate) fn follow(stream: ChildStderr) -> Self {
        let kept = Arc::default();
        let reading = tokio::spawn(read(stream, Arc::clone(&kept)));
        Self { kept, reading }
    }

    pub(crate) async fn explain(mut self, host: &str, port: u16) -> Option<DriverError> {
        if tokio::time::timeout(READ_LIMIT, &mut self.reading)
            .await
            .is_err()
        {
            self.reading.abort();
        }
        let text = String::from_utf8_lossy(&self.kept.lock().ok()?).into_owned();
        explain(&text, host, port)
    }
}

async fn read(mut stream: ChildStderr, kept: Arc<Mutex<Vec<u8>>>) {
    let mut buffer = [0; 1024];
    while let Ok(count) = stream.read(&mut buffer).await {
        if count == 0 {
            return;
        }
        if let Ok(mut kept) = kept.lock() {
            let space = KEPT_BYTES.saturating_sub(kept.len()).min(count);
            kept.extend(buffer.iter().take(space));
        }
    }
}

fn explain(text: &str, host: &str, port: u16) -> Option<DriverError> {
    let server = ServerAddress::new("SSH", host, port, ServerRoute::Direct);
    let endpoint = server.endpoint();
    let connection = |message| Some(DriverError::new(ErrorKind::Connection, message));
    if text.contains(REVOKED_KEY) {
        connection(format!(
            "The SSH host key of {endpoint} is revoked. Do not connect. Ask the owner of the server for the correct key."
        ))
    } else if text.contains(CHANGED_KEY) {
        connection(format!(
            "The SSH host key of {endpoint} is different from the trusted key. The server can be a different computer. Ask its owner for the correct key before you change the known-hosts file."
        ))
    } else if text.contains(UNKNOWN_KEY) {
        connection(format!(
            "The SSH host key of {endpoint} is not trusted yet. Choose Inspect host keys on the SSH tab, and compare the key with the owner of the server."
        ))
    } else if SIGN_IN.iter().any(|marker| text.contains(marker)) {
        Some(DriverError::new(
            ErrorKind::SshAuthentication,
            format!(
                "{endpoint} refused the SSH sign-in. Check the SSH user and the key or the password."
            ),
        ))
    } else if text.contains(CHANNEL_REFUSED) {
        connection(if text.contains(FORWARDING_FORBIDDEN) {
            format!(
                "The SSH server {endpoint} does not allow forwarding. Ask its owner to allow TCP forwarding for this user."
            )
        } else {
            format!(
                "The SSH server {endpoint} cannot reach the database. Check the database host and port as the SSH server sees them."
            )
        })
    } else {
        server.known_text_failure(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_openssh_failure_names_the_server_and_the_fix() {
        for (text, kind, expected) in [
            (
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.",
                ErrorKind::Connection,
                "different from the trusted key",
            ),
            (
                "No ED25519 host key is known for h and you have requested strict checking.\nHost key verification failed.",
                ErrorKind::Connection,
                "not trusted yet",
            ),
            (
                "root@h: Permission denied (publickey).",
                ErrorKind::SshAuthentication,
                "refused the SSH sign-in",
            ),
            (
                "ssh: connect to host h port 22: Connection refused",
                ErrorKind::Connection,
                "refused the connection. Check that SSH runs there",
            ),
            (
                "ssh: Could not resolve hostname h: Name or service not known",
                ErrorKind::Connection,
                "Cannot find the host h",
            ),
            (
                "ssh: connect to host h port 22: Operation timed out",
                ErrorKind::Timeout,
                "did not answer in time",
            ),
            (
                "ssh: connect to host h port 22: No route to host",
                ErrorKind::Connection,
                "Cannot reach h",
            ),
            (
                "kex_exchange_identification: Connection closed by remote host",
                ErrorKind::Connection,
                "closed the connection",
            ),
            (
                "channel 0: open failed: administratively prohibited: open failed\nstdio forwarding failed",
                ErrorKind::Connection,
                "does not allow forwarding",
            ),
            (
                "channel 0: open failed: connect failed: Connection refused\nstdio forwarding failed",
                ErrorKind::Connection,
                "cannot reach the database",
            ),
        ] {
            let error = explain(text, "h", 22).expect("a known failure");
            assert_eq!(error.kind, kind, "{text}");
            assert!(error.message.contains(expected), "{}", error.message);
        }
        assert!(explain("debug: nothing useful", "h", 22).is_none());
    }

    #[cfg(unix)]
    fn report(text: &str) {
        let mut child = tokio::process::Command::new("sh")
            .args(["-c", "printf '%s' \"$1\" >&2", "sh", text])
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        follow_session(child.stderr.take().unwrap(), "h", 22);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_connection_gives_the_reason_that_ssh_wrote() {
        let lost = |kind| DriverError::new(kind, "the server closed the connection");
        let failed = |text: &'static str, kind| {
            with_ssh_reason::<()>(async move {
                report(text);
                Err(lost(kind))
            })
        };
        let error = failed("Host key verification failed.", ErrorKind::Connection)
            .await
            .unwrap_err();
        assert!(error.message.contains("not trusted yet"));
        let error = failed("nothing useful", ErrorKind::Connection)
            .await
            .unwrap_err();
        assert_eq!(error.message, "the server closed the connection");
        let error = failed("Host key verification failed.", ErrorKind::Query)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Query);
    }
}
