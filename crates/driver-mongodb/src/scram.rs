use base64::{Engine, engine::general_purpose::STANDARD};
use choscordb_driver_api::{DriverError, ErrorKind, Result, lowercase_hex};
use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};

const MIN_ITERATIONS: u32 = 4096;
const MAX_ITERATIONS: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mechanism {
    Sha1,
    Sha256,
}

fn refused(message: &str) -> DriverError {
    DriverError::new(ErrorKind::Authentication, message)
}

fn broken() -> DriverError {
    refused("The server sent a sign-in answer that ChoscorDB cannot read.")
}

fn keyed<H: Mac + KeyInit>(key: &[u8], parts: &[&[u8]]) -> Result<Vec<u8>> {
    let mut mac = <H as KeyInit>::new_from_slice(key).map_err(|_| broken())?;
    for part in parts {
        mac.update(part);
    }
    Ok(mac.finalize().into_bytes().to_vec())
}

impl Mechanism {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Sha1 => "SCRAM-SHA-1",
            Self::Sha256 => "SCRAM-SHA-256",
        }
    }
    fn mac(self, key: &[u8], parts: &[&[u8]]) -> Result<Vec<u8>> {
        match self {
            Self::Sha1 => keyed::<Hmac<Sha1>>(key, parts),
            Self::Sha256 => keyed::<Hmac<Sha256>>(key, parts),
        }
    }
    fn hash(self, bytes: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha1 => Sha1::digest(bytes).to_vec(),
            Self::Sha256 => Sha256::digest(bytes).to_vec(),
        }
    }
    fn secret(self, user: &str, password: &str) -> Result<String> {
        match self {
            Self::Sha1 => Ok(lowercase_hex(&Md5::digest(format!(
                "{user}:mongo:{password}"
            )))),
            Self::Sha256 => stringprep::saslprep(password)
                .map(Into::into)
                .map_err(|_| refused("The password has a character that MongoDB does not accept.")),
        }
    }
    fn salted(self, secret: &str, salt: &[u8], iterations: u32) -> Result<Vec<u8>> {
        let mut block = self.mac(secret.as_bytes(), &[salt, &1u32.to_be_bytes()])?;
        let mut output = block.clone();
        for _ in 1..iterations {
            block = self.mac(secret.as_bytes(), &[&block])?;
            for (total, byte) in output.iter_mut().zip(&block) {
                *total ^= byte;
            }
        }
        Ok(output)
    }
}

pub(crate) struct Scram {
    mechanism: Mechanism,
    user: String,
    secret: String,
    nonce: String,
}

pub(crate) struct Proof {
    pub(crate) message: String,
    signature: Vec<u8>,
}

fn attribute<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.split(',')
        .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
}

impl Scram {
    pub(crate) fn new(
        mechanism: Mechanism,
        user: &str,
        password: &str,
        nonce: String,
    ) -> Result<Self> {
        Ok(Self {
            secret: mechanism.secret(user, password)?,
            user: user.replace('=', "=3D").replace(',', "=2C"),
            mechanism,
            nonce,
        })
    }

    fn opening(&self) -> String {
        format!("n={},r={}", self.user, self.nonce)
    }

    pub(crate) fn first(&self) -> String {
        format!("n,,{}", self.opening())
    }

    pub(crate) fn proof(&self, answer: &str) -> Result<Proof> {
        let nonce = attribute(answer, "r")
            .filter(|nonce| nonce.starts_with(&self.nonce) && nonce.len() > self.nonce.len())
            .ok_or_else(broken)?;
        let salt = attribute(answer, "s")
            .and_then(|salt| STANDARD.decode(salt).ok())
            .ok_or_else(broken)?;
        let iterations = attribute(answer, "i")
            .and_then(|count| count.parse().ok())
            .filter(|count| (MIN_ITERATIONS..=MAX_ITERATIONS).contains(count))
            .ok_or_else(broken)?;
        let salted = self.mechanism.salted(&self.secret, &salt, iterations)?;
        let client = self.mechanism.mac(&salted, &[b"Client Key"])?;
        let stored = self.mechanism.hash(&client);
        let without_proof = format!("c=biws,r={nonce}");
        let signed = format!("{},{answer},{without_proof}", self.opening());
        let signature = self.mechanism.mac(&stored, &[signed.as_bytes()])?;
        let proof: Vec<u8> = client
            .iter()
            .zip(&signature)
            .map(|(key, sign)| key ^ sign)
            .collect();
        let server = self.mechanism.mac(&salted, &[b"Server Key"])?;
        Ok(Proof {
            message: format!("{without_proof},p={}", STANDARD.encode(proof)),
            signature: self.mechanism.mac(&server, &[signed.as_bytes()])?,
        })
    }
}

impl Proof {
    pub(crate) fn verify(&self, answer: &str) -> Result<()> {
        let sent = attribute(answer, "v").and_then(|text| STANDARD.decode(text).ok());
        if sent.as_ref() == Some(&self.signature) {
            return Ok(());
        }
        Err(refused(
            "The server did not prove that it knows this password. Check that the host is correct.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_published_exchanges_match() {
        let scram = Scram::new(
            Mechanism::Sha256,
            "user",
            "pencil",
            "rOprNGfwEbeRWgbNEkqO".into(),
        )
        .unwrap();
        let answer = "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096";
        let proof = scram.proof(answer).unwrap();
        assert_eq!(
            proof.message,
            "c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,p=dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="
        );
        proof
            .verify("v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4=")
            .unwrap();
        assert!(proof.verify("v=AAAA").is_err());
        let scram = Scram::new(
            Mechanism::Sha1,
            "user",
            "pencil",
            "fyko+d2lbbFgONRv9qkxdawL".into(),
        )
        .unwrap();
        let answer = "r=fyko+d2lbbFgONRv9qkxdawLHo+Vgk7qvUOKUwuWLIWg4l/9SraGMHEE,s=rQ9ZY3MntBeuP3E1TDVC4w==,i=10000";
        assert_eq!(
            scram.proof(answer).unwrap().message,
            "c=biws,r=fyko+d2lbbFgONRv9qkxdawLHo+Vgk7qvUOKUwuWLIWg4l/9SraGMHEE,p=MC2T8BvbmWRckDw8oWl5IVghwCY="
        );
    }

    #[test]
    fn unsafe_answers_are_refused() {
        let scram = Scram::new(Mechanism::Sha256, "u", "p", "abc".into()).unwrap();
        for answer in [
            "",
            "r=abc,s=AAAA,i=4096",
            "r=xyzabc,s=AAAA,i=4096",
            "r=abcd,s=AAAA,i=1",
            "r=abcd,s=AAAA,i=99999999",
        ] {
            assert!(scram.proof(answer).is_err(), "{answer}");
        }
    }
}
