mod connector;
mod failure;
mod key;

use choscordb_driver_api::{DriverError, ErrorKind, Result, Secret, TlsIdentity};
use p12_keystore::{
    Certificate, EncryptionAlgorithm, KeyStore, KeyStoreEntry, MacAlgorithm, PrivateKeyChain,
};
use std::{io::Read, path::Path};
use zeroize::Zeroizing;

pub use connector::native_connector;
pub use failure::{TlsPolicy, TrustedRoots, client_certificate_refused, ssl_unavailable};

const FILE_LIMIT: u64 = 1024 * 1024;
const PEM_BEGIN: &[u8] = b"-----BEGIN ";
const BUNDLE_ITERATIONS: u32 = 2048;

pub struct ClientIdentity {
    pub archive: Zeroizing<Vec<u8>>,
    pub password: Secret,
}

fn invalid(message: impl Into<String>) -> DriverError {
    DriverError::new(ErrorKind::Tls, message)
}

fn read(path: &Path, name: &str) -> Result<Zeroizing<Vec<u8>>> {
    let unreadable = |_| {
        invalid(format!(
            "Cannot read the {name}. Check the path and the file permissions."
        ))
    };
    let too_large = || {
        DriverError::new(
            ErrorKind::ResourceLimit,
            format!("The {name} must be a regular file no larger than 1 MiB."),
        )
    };
    let metadata = std::fs::metadata(path).map_err(unreadable)?;
    if !metadata.is_file() || metadata.len() > FILE_LIMIT {
        return Err(too_large());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    std::fs::File::open(path)
        .map_err(unreadable)?
        .take(FILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(too_large());
    }
    Ok(bytes)
}

fn is_pem(bytes: &[u8]) -> bool {
    bytes
        .windows(PEM_BEGIN.len())
        .any(|window| window == PEM_BEGIN)
}

fn certificates(bytes: &[u8], name: &str) -> Result<Vec<Vec<u8>>> {
    let malformed = || {
        invalid(format!(
            "The {name} does not contain a valid certificate. Use a PEM or DER file."
        ))
    };
    let certificates: Vec<Vec<u8>> = if is_pem(bytes) {
        pem::parse_many(bytes)
            .map_err(|_| malformed())?
            .into_iter()
            .filter(|block| block.tag() == "CERTIFICATE")
            .map(pem::Pem::into_contents)
            .collect()
    } else {
        vec![bytes.to_vec()]
    };
    if certificates.is_empty()
        || certificates
            .iter()
            .any(|der| Certificate::from_der(der).is_err())
    {
        return Err(malformed());
    }
    Ok(certificates)
}

pub fn root_certificates(path: &Path) -> Result<Vec<Vec<u8>>> {
    const NAME: &str = "CA file";
    certificates(&read(path, NAME)?, NAME)
}

pub fn client_identity(identity: &TlsIdentity) -> Result<ClientIdentity> {
    const NAME: &str = "client certificate file";
    let certificate = read(&identity.path, NAME)?;
    let key = match &identity.key_path {
        Some(path) => read(path, "client key file")?,
        None if is_pem(&certificate) => certificate.clone(),
        None => {
            let password = identity.password.as_ref().map_or("", Secret::expose);
            return usable(
                ClientIdentity {
                    archive: certificate,
                    password: Secret::new(password),
                },
                "Cannot unlock the client certificate. Check the file and the key password.",
            );
        }
    };
    usable(
        bundle(
            &certificates(&certificate, NAME)?,
            &key::private_key(&key, identity.password.as_ref())?,
        )?,
        "The client key does not belong to the client certificate. Choose the key of this certificate.",
    )
}

fn usable(identity: ClientIdentity, message: &str) -> Result<ClientIdentity> {
    native_tls::Identity::from_pkcs12(&identity.archive, identity.password.expose())
        .map_err(|_| invalid(message))?;
    Ok(identity)
}

fn bundle(certificates: &[Vec<u8>], key: &[u8]) -> Result<ClientIdentity> {
    let failed = || invalid("Cannot use the client certificate with the client key.");
    let chain = certificates
        .iter()
        .map(|der| Certificate::from_der(der))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| failed())?;
    let key = p12_keystore::PrivateKey::from_der(key).map_err(|_| failed())?;
    let mut store = KeyStore::new();
    store.add_entry(
        "client",
        KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new("client", key, chain)),
    );
    let password = Secret::new(uuid::Uuid::new_v4().to_string());
    let archive = store
        .writer(password.expose())
        .encryption_algorithm(EncryptionAlgorithm::PbeWithShaAnd3KeyTripleDesCbc)
        .encryption_iterations(BUNDLE_ITERATIONS)
        .mac_algorithm(MacAlgorithm::HmacSha1)
        .mac_iterations(BUNDLE_ITERATIONS)
        .write()
        .map_err(|_| failed())?;
    Ok(ClientIdentity {
        archive: Zeroizing::new(archive),
        password,
    })
}
