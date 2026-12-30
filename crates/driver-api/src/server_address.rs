use crate::{DriverError, ErrorKind, Result, SocksProxy, SshTunnel};
use std::{io, time::Duration};

const LOOKUP_TEXT: &str = "failed to lookup address";
const WINDOWS_LOOKUP_CODES: [i32; 3] = [11001, 11002, 11004];
const OS_ERROR: &str = "(os error ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerRoute {
    Direct,
    Proxy,
    Ssh,
}

#[derive(Clone, Debug)]
pub struct ServerAddress {
    product: &'static str,
    host: String,
    port: u16,
    route: ServerRoute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    UnknownHost,
    Refused,
    Unreachable,
    TimedOut,
    Closed,
    AnotherProtocol,
}

const TEXT_CAUSES: [(&str, Cause); 8] = [
    (LOOKUP_TEXT, Cause::UnknownHost),
    ("Could not resolve hostname", Cause::UnknownHost),
    ("Connection refused", Cause::Refused),
    ("No route to host", Cause::Unreachable),
    ("Network is unreachable", Cause::Unreachable),
    ("timed out", Cause::TimedOut),
    ("Connection reset", Cause::Closed),
    ("Connection closed", Cause::Closed),
];

impl ServerAddress {
    pub fn new(product: &'static str, host: &str, port: u16, route: ServerRoute) -> Self {
        Self {
            product,
            host: host.to_owned(),
            port,
            route,
        }
    }

    pub fn routed(
        product: &'static str,
        host: &str,
        port: u16,
        ssh: Option<&SshTunnel>,
        proxy: Option<&SocksProxy>,
    ) -> Self {
        let route = if ssh.is_some() {
            ServerRoute::Ssh
        } else if proxy.is_some() {
            ServerRoute::Proxy
        } else {
            ServerRoute::Direct
        };
        Self::new(product, host, port, route)
    }

    pub async fn answer_within<T>(
        self,
        limit: Duration,
        connecting: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        match tokio::time::timeout(limit, connecting).await {
            Ok(result) => result,
            Err(_) => Err(self.timed_out()),
        }
    }

    pub(crate) fn endpoint(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub fn connection_failure(&self, error: &(dyn std::error::Error + 'static)) -> DriverError {
        let mut source = Some(error);
        while let Some(current) = source {
            if let Some(error) = current.downcast_ref::<io::Error>() {
                return self.explain(io_cause(error));
            }
            source = current.source();
        }
        self.text_failure(&error.to_string())
    }

    pub(crate) fn known_text_failure(&self, text: &str) -> Option<DriverError> {
        TEXT_CAUSES
            .iter()
            .find(|(marker, _)| text.contains(marker))
            .map(|(_, cause)| self.explain(*cause))
    }

    pub fn text_failure(&self, text: &str) -> DriverError {
        if let Some(error) = self.known_text_failure(text) {
            return error;
        }
        let code = text
            .rsplit_once(OS_ERROR)
            .and_then(|(_, rest)| rest.split_once(')'))
            .and_then(|(code, _)| code.parse().ok());
        self.explain(match code {
            Some(code) => io_cause(&io::Error::from_raw_os_error(code)),
            None => Cause::AnotherProtocol,
        })
    }

    pub fn closed_early(&self) -> DriverError {
        self.explain(Cause::Closed)
    }

    pub fn password_missing(&self) -> DriverError {
        DriverError::new(
            ErrorKind::Authentication,
            format!(
                "{} at {} requires a password. Edit the connection and enter the password.",
                self.product,
                self.endpoint()
            ),
        )
    }

    pub fn timed_out(&self) -> DriverError {
        self.explain(Cause::TimedOut)
    }

    fn explain(&self, cause: Cause) -> DriverError {
        let Self { product, host, .. } = self;
        let endpoint = self.endpoint();
        let kind = if cause == Cause::TimedOut {
            ErrorKind::Timeout
        } else {
            ErrorKind::Connection
        };
        if self.route == ServerRoute::Ssh {
            return DriverError::new(
                kind,
                format!(
                    "Could not connect to {product} at {endpoint} through SSH. Check the database host and port, the SSH sign-in, the SSH host key and that the SSH server allows forwarding."
                ),
            );
        }
        let text = match cause {
            Cause::UnknownHost => {
                format!("Cannot find the host {host}. Check the host name and the network.")
            }
            Cause::Refused => format!(
                "{endpoint} refused the connection. Check that {product} runs there and that the port is correct."
            ),
            Cause::Unreachable => {
                format!("Cannot reach {host}. Check the network, the VPN and the firewall.")
            }
            Cause::TimedOut => format!(
                "{product} at {endpoint} did not answer in time. Check the host, the port, the VPN and the firewall."
            ),
            Cause::Closed => format!(
                "{endpoint} closed the connection before the sign-in finished. Check that the port belongs to {product} and that the server accepts connections."
            ),
            Cause::AnotherProtocol => format!(
                "{endpoint} did not answer as {product}. Check the database type and the port."
            ),
        };
        DriverError::new(kind, text)
    }
}

fn reset_socket_refused_an_option(error: &io::Error) -> bool {
    cfg!(target_os = "macos") && error.raw_os_error().is_some()
}

fn io_cause(error: &io::Error) -> Cause {
    use io::ErrorKind as Io;
    if error.to_string().contains(LOOKUP_TEXT)
        || error
            .raw_os_error()
            .is_some_and(|code| cfg!(windows) && WINDOWS_LOOKUP_CODES.contains(&code))
    {
        return Cause::UnknownHost;
    }
    match error.kind() {
        Io::ConnectionRefused => Cause::Refused,
        Io::HostUnreachable
        | Io::NetworkUnreachable
        | Io::NetworkDown
        | Io::AddrNotAvailable
        | Io::PermissionDenied => Cause::Unreachable,
        Io::TimedOut => Cause::TimedOut,
        Io::ConnectionReset
        | Io::ConnectionAborted
        | Io::BrokenPipe
        | Io::UnexpectedEof
        | Io::NotConnected => Cause::Closed,
        Io::InvalidInput if reset_socket_refused_an_option(error) => Cause::Closed,
        _ => Cause::AnotherProtocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn an_option_that_a_reset_socket_refuses_is_a_closed_connection_on_macos() {
        const EINVAL: i32 = 22;
        let expected = if cfg!(target_os = "macos") {
            Cause::Closed
        } else {
            Cause::AnotherProtocol
        };
        assert!(io_cause(&io::Error::from_raw_os_error(EINVAL)) == expected);
    }

    fn server(host: &str, route: ServerRoute) -> ServerAddress {
        ServerAddress::new("MySQL", host, 3306, route)
    }

    #[test]
    fn each_transport_failure_names_the_server_and_its_cause() {
        let direct = server("db.example", ServerRoute::Direct);
        for (kind, expected) in [
            (io::ErrorKind::ConnectionRefused, "db.example:3306 refused"),
            (io::ErrorKind::HostUnreachable, "Cannot reach db.example"),
            (io::ErrorKind::ConnectionReset, "closed the connection"),
            (io::ErrorKind::UnexpectedEof, "closed the connection"),
            (io::ErrorKind::InvalidData, "did not answer as MySQL"),
        ] {
            let error = direct.connection_failure(&io::Error::from(kind));
            assert_eq!(error.kind, ErrorKind::Connection, "{kind:?}");
            assert!(error.message.contains(expected), "{}", error.message);
        }
        let late = direct.connection_failure(&io::Error::from(io::ErrorKind::TimedOut));
        assert_eq!(late.kind, ErrorKind::Timeout);
        assert_eq!(late.message, direct.timed_out().message);
    }

    #[test]
    fn a_text_only_failure_still_names_its_cause() {
        let direct = server("db.example", ServerRoute::Direct);
        let refused = io::Error::from(io::ErrorKind::ConnectionRefused);
        assert!(!refused.to_string().contains(OS_ERROR));
        let lookup = direct.text_failure("failed to lookup address information: unknown");
        assert!(
            lookup
                .message
                .starts_with("Cannot find the host db.example")
        );
        #[cfg(target_os = "linux")]
        assert!(
            direct
                .text_failure("Last error: Connection refused (os error 111)")
                .message
                .contains("refused the connection")
        );
    }

    #[test]
    fn an_ipv6_address_keeps_its_port_readable() {
        let error = server("::1", ServerRoute::Direct)
            .connection_failure(&io::Error::from(io::ErrorKind::ConnectionRefused));
        assert!(error.message.starts_with("[::1]:3306 refused"));
    }

    #[test]
    fn an_ssh_route_points_to_the_tunnel() {
        let error = server("db.internal", ServerRoute::Ssh).closed_early();
        assert!(error.message.contains("db.internal:3306 through SSH"));
    }
}
