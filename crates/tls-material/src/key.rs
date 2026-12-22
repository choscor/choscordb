use crate::{invalid, is_pem};
use choscordb_driver_api::{Result, Secret};
use pkcs8::{
    AlgorithmIdentifierRef, EncryptedPrivateKeyInfoRef, ObjectIdentifier, PrivateKeyInfoRef,
    der::{Decode, Encode, asn1::OctetStringRef},
};
use zeroize::Zeroizing;

const RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const ELLIPTIC_CURVE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
const LEGACY_ENCRYPTION: &str = "The client key uses an old encryption format. Convert it with: openssl pkcs8 -topk8 -in client.key -out client-key.pem";

fn malformed() -> choscordb_driver_api::DriverError {
    invalid("The client key file does not contain a valid private key. Use a PEM or DER file.")
}

pub(crate) fn private_key(bytes: &[u8], password: Option<&Secret>) -> Result<Zeroizing<Vec<u8>>> {
    if !is_pem(bytes) {
        return plain(bytes)
            .or_else(|_| pkcs1(bytes))
            .or_else(|_| sec1(bytes))
            .or_else(|_| decrypt(bytes, password));
    }
    for block in pem::parse_many(bytes).map_err(|_| malformed())? {
        let encrypted = block.headers().get("Proc-Type").is_some();
        let tag = block.tag().to_owned();
        let contents = Zeroizing::new(block.into_contents());
        return match tag.as_str() {
            "RSA PRIVATE KEY" | "EC PRIVATE KEY" if encrypted => Err(invalid(LEGACY_ENCRYPTION)),
            "PRIVATE KEY" => plain(&contents),
            "ENCRYPTED PRIVATE KEY" => decrypt(&contents, password),
            "RSA PRIVATE KEY" => pkcs1(&contents),
            "EC PRIVATE KEY" => sec1(&contents),
            _ => continue,
        };
    }
    Err(invalid(
        "The client certificate has no private key. Choose the client key file.",
    ))
}

fn plain(der: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    PrivateKeyInfoRef::from_der(der).map_err(|_| malformed())?;
    Ok(Zeroizing::new(der.to_vec()))
}

fn decrypt(der: &[u8], password: Option<&Secret>) -> Result<Zeroizing<Vec<u8>>> {
    let encrypted = EncryptedPrivateKeyInfoRef::from_der(der).map_err(|_| malformed())?;
    let password =
        password.ok_or_else(|| invalid("The client key is encrypted. Enter the key password."))?;
    let document = encrypted
        .decrypt(password.expose())
        .map_err(|_| invalid("Cannot unlock the client key. Check the key password."))?;
    Ok(Zeroizing::new(document.as_bytes().to_vec()))
}

fn wrap(algorithm: AlgorithmIdentifierRef<'_>, key: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let key = OctetStringRef::new(key).map_err(|_| malformed())?;
    PrivateKeyInfoRef::new(algorithm, key)
        .to_der()
        .map(Zeroizing::new)
        .map_err(|_| malformed())
}

fn pkcs1(der: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    pkcs1::RsaPrivateKeyRef::from_der(der).map_err(|_| malformed())?;
    wrap(
        AlgorithmIdentifierRef {
            oid: RSA,
            parameters: Some(pkcs8::der::asn1::AnyRef::NULL),
        },
        der,
    )
}

fn sec1(der: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let key = ::sec1::EcPrivateKey::from_der(der).map_err(|_| malformed())?;
    let curve = key
        .parameters
        .and_then(::sec1::EcParameters::named_curve)
        .ok_or_else(malformed)?;
    wrap(
        AlgorithmIdentifierRef {
            oid: ELLIPTIC_CURVE,
            parameters: Some((&curve).into()),
        },
        der,
    )
}
