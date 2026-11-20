//! Password-derived keys (plan 0004 §Keys, ADR 0006).
//!
//! `root = Argon2id(password, salt)`; `auth = HKDF-SHA256(root, "mara/auth")` is what a
//! client sends to log in (the server stores only `SHA-256(auth)`);
//! `kek = HKDF-SHA256(root, "mara/kek")` never leaves the device and wraps the account's
//! random master key for encrypted accounts (plan 0006).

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

/// Both password-derived keys.
pub struct Derived {
    pub auth: AuthKey,
    /// Key-encryption key: unwraps the master key. Never sent anywhere.
    pub kek: [u8; 32],
}

/// Derive the login key and the key-encryption key. Deliberately slow (Argon2id): this is
/// what makes guessing passwords expensive.
pub fn derive(password: &str, salt: &[u8]) -> Result<Derived, String> {
    let params = Params::new(MEMORY_KIB, PASSES, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut root = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut root)
        .map_err(|e| e.to_string())?;
    let hk = Hkdf::<Sha256>::new(None, &root);
    let mut auth = [0u8; 32];
    let mut kek = [0u8; 32];
    hk.expand(b"mara/auth", &mut auth)
        .map_err(|e| e.to_string())?;
    hk.expand(b"mara/kek", &mut kek)
        .map_err(|e| e.to_string())?;
    Ok(Derived {
        auth: AuthKey(auth),
        kek,
    })
}

/// Just the login key (what the server needs to create an account).
pub fn derive_auth(password: &str, salt: &[u8]) -> Result<AuthKey, String> {
    Ok(derive(password, salt)?.auth)
}

/// An encrypted account's master key: random, created by the first device, stored on the
/// server only wrapped with a `kek`.
#[derive(Clone, PartialEq, Eq)]
pub struct MasterKey(pub [u8; 32]);

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(…)")
    }
}

impl MasterKey {
    pub fn generate() -> Result<Self, String> {
        let mut k = [0u8; 32];
        getrandom::fill(&mut k).map_err(|e| e.to_string())?;
        Ok(Self(k))
    }

    /// `nonce (24) · XChaCha20-Poly1305(kek, master key)`.
    pub fn wrap(&self, kek: &[u8; 32]) -> Result<Vec<u8>, String> {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
        crate::codec::seal_with(kek, &nonce, b"mara/master-key", &self.0)
    }

    pub fn unwrap(kek: &[u8; 32], wrapped: &[u8]) -> Result<Self, String> {
        let k = crate::codec::open_with(kek, b"mara/master-key", wrapped)
            .map_err(|_| "the master key doesn't open with this password".to_owned())?;
        Ok(Self(
            k.try_into()
                .map_err(|_| "bad master key length".to_owned())?,
        ))
    }

    /// A purpose-specific key derived from the master key.
    pub fn subkey(&self, label: &str) -> [u8; 32] {
        let mut out = [0u8; 32];
        Hkdf::<Sha256>::new(None, &self.0)
            .expand(label.as_bytes(), &mut out)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        out
    }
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
    fn master_key_wraps_and_only_the_right_kek_opens_it() {
        let salt = [1u8; SALT_LEN];
        let good = derive("pw one", &salt).unwrap();
        let bad = derive("pw two", &salt).unwrap();
        assert_ne!(good.kek, good.auth.0, "auth and kek must differ");
        let mk = MasterKey::generate().unwrap();
        let wrapped = mk.wrap(&good.kek).unwrap();
        assert_eq!(MasterKey::unwrap(&good.kek, &wrapped).unwrap(), mk);
        assert!(MasterKey::unwrap(&bad.kek, &wrapped).is_err());
        assert_ne!(mk.subkey("a"), mk.subkey("b"));
        assert_eq!(format!("{mk:?}"), "MasterKey(…)");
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
