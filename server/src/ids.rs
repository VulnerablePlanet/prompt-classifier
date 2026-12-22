//! ULIDs, tokens aleatorios y hashes auxiliares.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Alfabeto Crockford Base32 (sin I, L, O ni U).
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const ULID_LEN: usize = 26;
const TIMESTAMP_CHARS: usize = 10;

/// Genera un ULID de 26 caracteres con timestamp + aleatoriedad (UUID v7).
#[must_use]
pub fn new_ulid() -> String {
    encode_ulid(uuid::Uuid::now_v7().as_bytes())
}

fn encode_ulid(bytes: &[u8; 16]) -> String {
    let mut timestamp = 0u64;
    for byte in bytes.iter().take(6) {
        timestamp = (timestamp << 8) | u64::from(*byte);
    }
    let mut randomness = 0u128;
    for byte in bytes.iter().skip(6) {
        randomness = (randomness << 8) | u128::from(*byte);
    }

    let mut out = [0u8; ULID_LEN];
    for slot in out.iter_mut().take(TIMESTAMP_CHARS).rev() {
        *slot = crockford_char(u128::from(timestamp & 0x1F));
        timestamp >>= 5;
    }
    for slot in out.iter_mut().skip(TIMESTAMP_CHARS).rev() {
        *slot = crockford_char(randomness & 0x1F);
        randomness >>= 5;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn crockford_char(value: u128) -> u8 {
    let index = usize::try_from(value & 0x1F).unwrap_or(0);
    CROCKFORD.get(index).copied().unwrap_or(b'0')
}

/// `true` si el texto es un ULID canónico de 26 caracteres.
#[must_use]
pub fn is_valid_ulid(value: &str) -> bool {
    value.len() == ULID_LEN && value.bytes().all(|byte| CROCKFORD.contains(&byte))
}

/// Token opaco aleatorio de 256 bits en base64url sin padding.
#[must_use]
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// SHA-256 en hexadecimal minúscula (tokens nunca se guardan en claro).
#[must_use]
pub fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulid_valido_y_unico() {
        let first = new_ulid();
        let second = new_ulid();
        assert!(is_valid_ulid(&first));
        assert_ne!(first, second);
        assert!(!is_valid_ulid("no-es-ulid"));
        assert!(!is_valid_ulid(&"I".repeat(26)));
    }

    #[test]
    fn token_aleatorio_y_hash_estables() {
        let first = random_token();
        let second = random_token();
        assert_ne!(first, second);
        assert_eq!(sha256_hex("abc"), sha256_hex("abc"));
        assert_ne!(sha256_hex("abc"), "abc");
    }
}
