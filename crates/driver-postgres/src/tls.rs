use choscordb_driver_api::{DriverError, Result, TlsIdentity, TlsMode};
use choscordb_tls_material::{
    TlsPolicy, client_certificate_refused, native_connector, ssl_unavailable,
};
use postgres_native_tls::MakeTlsConnector;
use std::{error::Error as _, path::PathBuf};

const DECLINED: &str = "server does not support TLS";

pub async fn connector(
    mode: TlsMode,
    root: Option<PathBuf>,
    identity: Option<TlsIdentity>,
) -> Result<MakeTlsConnector> {
    native_connector(mode, root, identity)
        .await
        .map(MakeTlsConnector::new)
}

pub fn failure(policy: &TlsPolicy, error: &tokio_postgres::Error) -> Option<DriverError> {
    let mut source = error.source();
    while let Some(cause) = source {
        if cause.is::<native_tls::Error>() {
            return Some(policy.handshake_failure(&cause.to_string()));
        }
        let text = cause.to_string();
        if text == DECLINED {
            return Some(ssl_unavailable());
        }
        if let Some(refused) = client_certificate_refused(&text) {
            return Some(refused);
        }
        source = cause.source();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nonverifying_modes_ignore_saved_root_certificate() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing-ca.pem");
        for mode in [TlsMode::Prefer, TlsMode::Require] {
            assert!(connector(mode, Some(missing.clone()), None).await.is_ok());
        }
        assert!(
            connector(TlsMode::VerifyCa, Some(missing), None)
                .await
                .is_err()
        );
    }
}
