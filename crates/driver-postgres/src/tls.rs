use choscordb_driver_api::{DriverError, ErrorKind, Result, TlsIdentity, TlsMode};
use choscordb_tls_material::{
    TlsPolicy, client_certificate_refused, client_identity, root_certificates, ssl_unavailable,
};
use postgres_native_tls::MakeTlsConnector;
use std::{error::Error as _, path::PathBuf};

const DECLINED: &str = "server does not support TLS";

pub async fn connector(
    mode: TlsMode,
    root: Option<PathBuf>,
    identity: Option<TlsIdentity>,
) -> Result<MakeTlsConnector> {
    tokio::task::spawn_blocking(move || {
        let mut builder = native_tls::TlsConnector::builder();
        builder.danger_accept_invalid_hostnames(matches!(
            mode,
            TlsMode::Prefer | TlsMode::Require | TlsMode::VerifyCa
        ));
        builder.danger_accept_invalid_certs(matches!(mode, TlsMode::Prefer | TlsMode::Require));
        if let Some(path) = root.filter(|_| matches!(mode, TlsMode::VerifyCa | TlsMode::VerifyFull))
        {
            builder.disable_built_in_roots(true);
            for der in root_certificates(&path)? {
                builder.add_root_certificate(
                    native_tls::Certificate::from_der(&der)
                        .map_err(|_| DriverError::new(ErrorKind::Tls, "Invalid CA certificate"))?,
                );
            }
        }
        if let Some(identity) = identity.filter(|_| mode != TlsMode::Disable) {
            let identity = client_identity(&identity)?;
            builder.identity(
                native_tls::Identity::from_pkcs12(&identity.archive, identity.password.expose())
                    .map_err(|_| {
                        DriverError::new(
                            ErrorKind::Tls,
                            "Cannot unlock the client certificate. Check the file and the key password.",
                        )
                    })?,
            );
        }
        builder
            .build()
            .map(MakeTlsConnector::new)
            .map_err(|_| DriverError::new(ErrorKind::Tls, "Cannot initialize TLS"))
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Internal, "TLS worker failed"))?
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
