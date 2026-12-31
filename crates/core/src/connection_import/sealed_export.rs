use super::ImportFailure;
use aes::Aes256;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::Sha256;

const HEADER: [u8; 2] = [3, 1];
const ROUNDS: u32 = 10_000;
const NOT_WHOLE: &str = "This TablePlus export is not complete.";

pub(super) fn is_sealed(bytes: &[u8]) -> bool {
    bytes.starts_with(&HEADER)
}

fn key(password: &str, salt: &[u8]) -> [u8; 32] {
    pbkdf2::pbkdf2_hmac_array::<Sha1, 32>(password.as_bytes(), salt, ROUNDS)
}

pub(super) fn opened(bytes: &[u8], password: &str) -> Result<Vec<u8>, ImportFailure> {
    let not_whole = || ImportFailure::Unreadable(NOT_WHOLE.into());
    let (signed, seal) = bytes.split_last_chunk::<32>().ok_or_else(not_whole)?;
    let rest = signed.strip_prefix(&HEADER).ok_or_else(not_whole)?;
    let (cipher_salt, rest) = rest.split_first_chunk::<8>().ok_or_else(not_whole)?;
    let (seal_salt, rest) = rest.split_first_chunk::<8>().ok_or_else(not_whole)?;
    let (iv, body) = rest.split_first_chunk::<16>().ok_or_else(not_whole)?;
    let mut check =
        Hmac::<Sha256>::new_from_slice(&key(password, seal_salt)).map_err(|_| not_whole())?;
    check.update(signed);
    if check.verify_slice(seal).is_err() {
        return Err(ImportFailure::Locked {
            tried: !password.is_empty(),
        });
    }
    let mut body = body.to_vec();
    cbc::Decryptor::<Aes256>::new(&key(password, cipher_salt).into(), &(*iv).into())
        .decrypt_padded::<Pkcs7>(&mut body)
        .map(<[u8]>::to_vec)
        .map_err(|_| not_whole())
}
