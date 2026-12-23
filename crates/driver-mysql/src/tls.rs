use crate::connection::Server;
use choscordb_driver_api::{DriverError, ErrorKind, Result, TlsIdentity, TlsMode};
use choscordb_tls_material::{
    client_certificate_refused, client_identity, root_certificates, ssl_unavailable,
};
use mysql_async::{ClientIdentity, SslOpts};
use std::path::PathBuf;

pub async fn options(
    mode: TlsMode,
    root: Option<PathBuf>,
    identity: Option<TlsIdentity>,
) -> Result<Option<SslOpts>> {
    if mode == TlsMode::Disable {
        return Ok(None);
    }
    tokio::task::spawn_blocking(move || {
        let mut options = SslOpts::default()
            .with_danger_accept_invalid_certs(matches!(mode, TlsMode::Prefer | TlsMode::Require))
            .with_danger_skip_domain_validation(matches!(
                mode,
                TlsMode::Prefer | TlsMode::Require | TlsMode::VerifyCa
            ));
        if let Some(path) = root.filter(|_| matches!(mode, TlsMode::VerifyCa | TlsMode::VerifyFull))
        {
            let roots = root_certificates(&path)?.into_iter().map(Into::into);
            options = options
                .with_disable_built_in_roots(true)
                .with_root_certs(roots.collect());
        }
        if let Some(identity) = identity {
            let identity = client_identity(&identity)?;
            options = options.with_client_identity(Some(
                ClientIdentity::new(identity.archive.to_vec().into())
                    .with_password(identity.password.expose().to_owned()),
            ));
        }
        Ok(Some(options))
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Internal, "MySQL TLS worker failed"))?
}

pub(crate) fn failure(server: &Server, error: mysql_async::Error) -> DriverError {
    match error {
        mysql_async::Error::Io(mysql_async::IoError::Tls(error)) => {
            server.tls.handshake_failure(&error.to_string())
        }
        mysql_async::Error::Driver(mysql_async::DriverError::NoClientSslFlagFromServer) => {
            ssl_unavailable()
        }
        mysql_async::Error::Io(mysql_async::IoError::Io(error)) => {
            client_certificate_refused(&error.to_string())
                .unwrap_or_else(|| server.address.connection_failure(&error))
        }
        error => {
            let error = super::normalize(error);
            if error.kind == ErrorKind::Disconnected {
                server.address.closed_early()
            } else {
                error
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nonverifying_mode_ignores_saved_root_certificate() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing-ca.pem");
        assert!(
            options(TlsMode::Require, Some(missing.clone()), None)
                .await
                .is_ok()
        );
        assert!(
            options(TlsMode::VerifyCa, Some(missing), None)
                .await
                .is_err()
        );
    }
}
