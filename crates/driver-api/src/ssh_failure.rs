use crate::{DriverError, ErrorKind, ServerAddress, ServerRoute};
use std::{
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
            ErrorKind::Authentication,
            format!(
                "{endpoint} refused the SSH sign-in. Check the SSH user and the key or the password."
            ),
        ))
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
                ErrorKind::Authentication,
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
        ] {
            let error = explain(text, "h", 22).expect("a known failure");
            assert_eq!(error.kind, kind, "{text}");
            assert!(error.message.contains(expected), "{}", error.message);
        }
        assert!(explain("debug: nothing useful", "h", 22).is_none());
    }
}
