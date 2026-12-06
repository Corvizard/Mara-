//! How notes look on the server (plan 0006): unchanged for plain accounts; for encrypted
//! accounts, opaque IDs and authenticated encryption (XChaCha20-Poly1305).
//!
//! Encryption is deterministic (a synthetic nonce from an HMAC of the plaintext): equal
//! records encrypt equally, so the server can still drop duplicates. It reveals only
//! "these two are the same", never contents.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::keys::{MasterKey, to_hex};

const NONCE: usize = 24;

fn hmac(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    for p in parts {
        m.update(p);
    }
    m.finalize().into_bytes().into()
}

/// `nonce · ciphertext` with `aad` authenticated alongside.
pub(crate) fn seal_with(
    key: &[u8; 32],
    nonce: &[u8; NONCE],
    aad: &[u8],
    plain: &[u8],
) -> Result<Vec<u8>, String> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let ct = cipher
        .encrypt(&XNonce::from(*nonce), Payload { msg: plain, aad })
        .map_err(|_| "encryption failed".to_owned())?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ct);
    Ok(out)
}

pub(crate) fn open_with(key: &[u8; 32], aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < NONCE {
        return Err("ciphertext too short".into());
    }
    let (nonce, ct) = sealed.split_at(NONCE);
    let nonce = XNonce::try_from(nonce).map_err(|_| "bad nonce".to_owned())?;
    XChaCha20Poly1305::new(key.into())
        .decrypt(&nonce, Payload { msg: ct, aad })
        .map_err(|_| "can't decrypt: wrong key, or the data was altered".to_owned())
}

pub struct Keys {
    records: [u8; 32],
    note_id: [u8; 32],
    blob_id: [u8; 32],
    nonce: [u8; 32],
}

pub enum Codec {
    Plain,
    Encrypted(Box<Keys>),
}

impl Codec {
    pub fn encrypted(mk: &MasterKey) -> Self {
        Codec::Encrypted(Box::new(Keys {
            records: mk.subkey("mara/records"),
            note_id: mk.subkey("mara/note-id"),
            blob_id: mk.subkey("mara/blob-id"),
            nonce: mk.subkey("mara/nonce"),
        }))
    }

    pub fn is_encrypted(&self) -> bool {
        matches!(self, Codec::Encrypted(_))
    }

    /// The note's ID on the server: its local ID, or an opaque HMAC of it (32 hex chars,
    /// which still passes the server's ID check).
    pub fn server_note_id(&self, local: &str) -> String {
        match self {
            Codec::Plain => local.to_owned(),
            Codec::Encrypted(k) => to_hex(&hmac(&k.note_id, &[local.as_bytes()])[..16]),
        }
    }

    fn seal(k: &Keys, aad: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
        // The AAD's length goes in first, so no two (aad, plaintext) pairs can feed the
        // HMAC the same bytes, whatever lengths IDs have (plan 0021 review R8). Nonces
        // aren't checked on opening, so records sealed before this still open.
        let n = hmac(&k.nonce, &[&(aad.len() as u64).to_le_bytes(), aad, plain]);
        seal_with(&k.records, n[..NONCE].try_into().unwrap(), aad, plain)
    }

    /// A record as sent: the Yjs update, or (encrypted) the local note ID and the update,
    /// sealed and bound to the server note ID.
    pub fn seal_record(&self, local: &str, update: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Codec::Plain => Ok(update.to_vec()),
            Codec::Encrypted(k) => {
                let mut plain = vec![local.len() as u8];
                plain.extend_from_slice(local.as_bytes());
                plain.extend_from_slice(update);
                Self::seal(k, self.server_note_id(local).as_bytes(), &plain)
            }
        }
    }

    /// Undo [`Codec::seal_record`]: returns (local note ID, Yjs update). Rejects records
    /// that don't belong to `server_id`.
    pub fn open_record(&self, server_id: &str, body: &[u8]) -> Result<(String, Vec<u8>), String> {
        match self {
            Codec::Plain => Ok((server_id.to_owned(), body.to_vec())),
            Codec::Encrypted(k) => {
                let plain = open_with(&k.records, server_id.as_bytes(), body)?;
                let n = *plain.first().ok_or("empty record")? as usize;
                let local = std::str::from_utf8(plain.get(1..1 + n).ok_or("bad record")?)
                    .map_err(|_| "bad note id")?
                    .to_owned();
                if self.server_note_id(&local) != server_id {
                    return Err("record belongs to a different note".into());
                }
                Ok((local, plain[1 + n..].to_vec()))
            }
        }
    }

    /// An image's ID on the server, from the SHA-256 of its plaintext bytes.
    pub fn server_blob_id(&self, sha256: &[u8; 32]) -> String {
        match self {
            Codec::Plain => to_hex(sha256),
            Codec::Encrypted(k) => to_hex(&hmac(&k.blob_id, &[sha256])),
        }
    }

    pub fn seal_blob(&self, sha256: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Codec::Plain => Ok(data.to_vec()),
            Codec::Encrypted(k) => Self::seal(k, self.server_blob_id(sha256).as_bytes(), data),
        }
    }

    pub fn open_blob(&self, sha256: &[u8; 32], body: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Codec::Plain => Ok(body.to_vec()),
            Codec::Encrypted(k) => {
                open_with(&k.records, self.server_blob_id(sha256).as_bytes(), body)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc() -> Codec {
        Codec::encrypted(&MasterKey([9u8; 32]))
    }

    #[test]
    fn records_round_trip_and_hide_everything() {
        let c = enc();
        let sid = c.server_note_id("18e9d8fb7db0b3790");
        assert_eq!(sid.len(), 32);
        assert!(crate::proto::valid_note_id(&sid));
        assert_ne!(sid, "18e9d8fb7db0b3790");
        let body = c.seal_record("18e9d8fb7db0b3790", b"secret title").unwrap();
        assert!(!body.windows(6).any(|w| w == b"secret"));
        assert!(!body.windows(9).any(|w| w == b"18e9d8fb7"));
        let (local, update) = c.open_record(&sid, &body).unwrap();
        assert_eq!(
            (local.as_str(), update.as_slice()),
            ("18e9d8fb7db0b3790", &b"secret title"[..])
        );
    }

    #[test]
    fn deterministic_so_the_server_can_dedupe() {
        let c = enc();
        assert_eq!(
            c.seal_record("n1", b"x").unwrap(),
            c.seal_record("n1", b"x").unwrap()
        );
        assert_ne!(
            c.seal_record("n1", b"x").unwrap(),
            c.seal_record("n1", b"y").unwrap()
        );
        assert_ne!(
            c.seal_record("n1", b"x").unwrap(),
            c.seal_record("n2", b"x").unwrap()
        );
    }

    #[test]
    fn tampering_and_misplacement_are_rejected() {
        let c = enc();
        let sid = c.server_note_id("n1");
        let mut body = c.seal_record("n1", b"hello").unwrap();
        *body.last_mut().unwrap() ^= 1;
        assert!(c.open_record(&sid, &body).is_err(), "flipped bit");
        let body = c.seal_record("n1", b"hello").unwrap();
        assert!(
            c.open_record(&c.server_note_id("n2"), &body).is_err(),
            "moved to another note"
        );
        let other = Codec::encrypted(&MasterKey([8u8; 32]));
        assert!(
            other.open_record(&sid, &body).is_err(),
            "other account's key"
        );
    }

    #[test]
    fn blobs_round_trip() {
        let c = enc();
        let sha = [5u8; 32];
        let body = c.seal_blob(&sha, b"\x89PNG image").unwrap();
        assert_ne!(c.server_blob_id(&sha), to_hex(&sha));
        assert_eq!(c.open_blob(&sha, &body).unwrap(), b"\x89PNG image");
        assert!(c.open_blob(&[6u8; 32], &body).is_err());
    }

    #[test]
    fn plain_is_a_no_op() {
        let c = Codec::Plain;
        assert_eq!(c.server_note_id("n1"), "n1");
        assert_eq!(c.seal_record("n1", b"u").unwrap(), b"u");
        assert_eq!(
            c.open_record("n1", b"u").unwrap(),
            ("n1".to_owned(), b"u".to_vec())
        );
    }
}
