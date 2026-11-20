//! Password-derived keys (plan 0004 §Keys, ADR 0006).
//!
//! `root = Argon2id(password, salt)`; `auth = HKDF-SHA256(root, "mara/auth")` is what a
//! client sends to log in. The server stores only `SHA-256(auth)`. Phase 2 adds
//! `kek = HKDF-SHA256(root, "mara/kek")`, which never leaves the device.

use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};

/// Argon2id cost: 64 MiB, 3 passes, 1 lane. Tuned to stay usable on phones.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;

pub const SALT_LEN: usize = 16;

/// The login key derived from a password. Not reversible to the password.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthKey(pub [u8; 32]);

impl std::fmt::Debug for AuthKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthKey(…)") // never print key material
    }
}

/// Derive the login key. Deliberately slow (Argon2id): this is what makes guessing
/// passwords expensive.
pub fn derive_auth(password: &str, salt: &[u8]) -> Result<AuthKey, String> {
    let params = Params::new(MEMORY_KIB, PASSES, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut root = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut root)
        .map_err(|e| e.to_string())?;
    let mut auth = [0u8; 32];
    Hkdf::<Sha256>::new(None, &root)
        .expand(b"mara/auth", &mut auth)
        .map_err(|e| e.to_string())?;
    Ok(AuthKey(auth))
}

/// What the server stores and compares: `SHA-256(auth)`. A fast hash is fine here because
/// `auth` is high-entropy; offline guessing still pays the full Argon2id per guess.
pub fn auth_hash(auth: &AuthKey) -> [u8; 32] {
    Sha256::digest(auth.0).into()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_inputs_same_key_and_salt_matters() {
        let salt = [7u8; SALT_LEN];
        let a = derive_auth("correct horse", &salt).unwrap();
        assert_eq!(a, derive_auth("correct horse", &salt).unwrap());
        assert_ne!(a, derive_auth("correct horse", &[8u8; SALT_LEN]).unwrap());
        assert_ne!(a, derive_auth("wrong horse", &salt).unwrap());
        assert_eq!(format!("{a:?}"), "AuthKey(…)");
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(
            from_hex(&to_hex(&[0, 1, 254, 255])).unwrap(),
            vec![0, 1, 254, 255]
        );
        assert!(from_hex("abc").is_none());
        assert!(from_hex("zz").is_none());
    }
}
