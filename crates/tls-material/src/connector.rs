use crate::{client_identity, root_certificates};
use choscordb_driver_api::{DriverError, ErrorKind, Result, TlsIdentity, TlsMode};
use std::path::PathBuf;

pub async fn native_connector(
    mode: TlsMode,
    root: Option<PathBuf>,
    identity: Option<TlsIdentity>,
) -> Result<native_tls::TlsConnector> {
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
            .map_err(|_| DriverError::new(ErrorKind::Tls, "Cannot initialize TLS"))
    })
    .await
    .map_err(|_| DriverError::new(ErrorKind::Internal, "TLS worker failed"))?
}
