use choscordb_driver_api::{DriverError, ErrorKind, TlsMode};

const NAME_MARKERS: [&str; 6] = [
    "hostname mismatch",
    "host name",
    "host names",
    "ip address mismatch",
    "cn name does not match",
    "name mismatch",
];
const EXPIRY_MARKERS: [&str; 2] = ["expired", "validity period"];
const TRUST_MARKERS: [&str; 6] = [
    "certificate verify failed",
    "not trusted",
    "self-signed",
    "self signed",
    "unable to get",
    "unknown ca",
];

const CLIENT_CERTIFICATE_ALERTS: [&str; 6] = [
    "alert unknown ca",
    "alert bad certificate",
    "alert certificate required",
    "alert certificate expired",
    "alert certificate revoked",
    "alert certificate unknown",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrustedRoots {
    #[default]
    SystemUntilFileChosen,
    ChosenFile,
    SystemOnly,
}

impl TrustedRoots {
    pub fn for_file<T>(file: Option<&T>) -> Self {
        if file.is_some() {
            Self::ChosenFile
        } else {
            Self::SystemUntilFileChosen
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TlsPolicy {
    pub mode: TlsMode,
    pub roots: TrustedRoots,
}

pub fn ssl_unavailable() -> DriverError {
    DriverError::new(
        ErrorKind::Tls,
        "The server does not support SSL. Turn off Use SSL, or turn on SSL on the server.",
    )
}

pub fn client_certificate_refused(detail: &str) -> Option<DriverError> {
    let lower = detail.to_lowercase();
    CLIENT_CERTIFICATE_ALERTS
        .iter()
        .any(|alert| lower.contains(alert))
        .then(|| {
            DriverError::new(
                ErrorKind::Tls,
                "The server did not accept the client certificate. Choose a certificate and a key that this server trusts on the SSL tab.",
            )
        })
}

impl TlsPolicy {
    pub fn handshake_failure(&self, detail: &str) -> DriverError {
        client_certificate_refused(detail)
            .unwrap_or_else(|| DriverError::new(ErrorKind::Tls, self.explain(detail)))
    }

    fn explain(&self, detail: &str) -> String {
        let lower = detail.to_lowercase();
        let mentions = |markers: &[&str]| markers.iter().any(|marker| lower.contains(marker));
        let verifies = matches!(self.mode, TlsMode::VerifyCa | TlsMode::VerifyFull);
        if verifies && mentions(&NAME_MARKERS) {
            match self.roots {
                TrustedRoots::SystemOnly => {
                    "The server certificate does not match the host name. Check the host."
                }
                TrustedRoots::SystemUntilFileChosen | TrustedRoots::ChosenFile => {
                    "The server certificate does not match the host name. Check the host, or choose the Verify CA mode."
                }
            }
            .into()
        } else if verifies && mentions(&EXPIRY_MARKERS) {
            "The server certificate is expired or not valid yet. Renew it on the server.".into()
        } else if verifies && mentions(&TRUST_MARKERS) {
            match self.roots {
                TrustedRoots::ChosenFile => {
                    "The CA file did not sign the server certificate. Choose the CA file of this server."
                }
                TrustedRoots::SystemUntilFileChosen => {
                    "The server certificate is not signed by a trusted authority. Choose its CA file on the SSL tab."
                }
                TrustedRoots::SystemOnly => {
                    "The server certificate is not signed by a trusted authority. Add its authority to the system certificates."
                }
            }
            .into()
        } else {
            format!("Could not open the SSL connection: {detail}")
        }
    }
}
