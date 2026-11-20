//! The server's disk layout (plan 0005):
//!
//! ```text
//! <data>/secret                         random; makes fake salts for unknown users
//! <data>/users/<user>.json              {"salt": hex, "auth_hash": hex}
//! <data>/users/<user>.key               encrypted accounts: the wrapped master key (opaque)
//! <data>/notes/<user>/<note>/records    append-only frames: len (u32 LE) · Yjs update
//! <data>/notes/<user>/<note>/deleted    present = note deleted (until edited again)
//! <data>/blobs/<user>/<sha256>          image bytes
//! ```
//!
//! The server never interprets record contents; Yjs merges them on the devices.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use mara_sync::keys::{self, AuthKey, SALT_LEN};
use mara_sync::proto::{MAX_RECORD, valid_note_id, valid_user};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
struct UserFile {
    salt: String,
    auth_hash: String,
}

/// One note's record log, indexed in memory once read.
struct Log {
    path: PathBuf,
    /// (offset of body, length) per record; a record's number is its index.
    records: Vec<(u64, u32)>,
    hashes: HashSet<[u8; 32]>,
}

pub struct NoteSummary {
    pub id: String,
    pub count: usize,
    pub deleted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyRefused {
    AlreadySet,
    HasNotes,
    Io(String),
}

pub struct Store {
    dir: PathBuf,
    secret: [u8; 32],
    logs: Mutex<HashMap<(String, String), Log>>,
    tokens: Mutex<HashMap<String, String>>,
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS random number generator unavailable");
    b
}

impl Store {
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(dir.join("users"))?;
        let secret_path = dir.join("secret");
        let secret = match fs::read(&secret_path) {
            Ok(b) if b.len() == 32 => b.try_into().unwrap(),
            _ => {
                let s = random::<32>();
                fs::write(&secret_path, s)?;
                s
            }
        };
        Ok(Self {
            dir,
            secret,
            logs: Mutex::default(),
            tokens: Mutex::default(),
        })
    }

    fn user_path(&self, user: &str) -> PathBuf {
        self.dir.join("users").join(format!("{user}.json"))
    }

    /// Create or replace an account. The password is turned into `auth` exactly as a
    /// client does it, then only `SHA-256(auth)` is stored.
    pub fn set_user(&self, user: &str, password: &str) -> Result<(), String> {
        if !valid_user(user) {
            return Err("usernames are 1-32 of a-z, 0-9, _ and -".into());
        }
        let salt = random::<SALT_LEN>();
        let auth = keys::derive_auth(password, &salt)?;
        let file = UserFile {
            salt: keys::to_hex(&salt),
            auth_hash: keys::to_hex(&keys::auth_hash(&auth)),
        };
        let json = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        fs::write(self.user_path(user), json).map_err(|e| e.to_string())
    }

    fn read_user(&self, user: &str) -> Option<UserFile> {
        if !valid_user(user) {
            return None;
        }
        serde_json::from_slice(&fs::read(self.user_path(user)).ok()?).ok()
    }

    /// The user's salt; for unknown users a stable fake one, so the endpoint doesn't
    /// reveal which accounts exist.
    pub fn salt(&self, user: &str) -> Vec<u8> {
        if let Some(salt) = self.read_user(user).and_then(|u| keys::from_hex(&u.salt)) {
            return salt;
        }
        let mut h = Sha256::new();
        h.update(self.secret);
        h.update(user.as_bytes());
        h.finalize()[..SALT_LEN].to_vec()
    }

    /// Check a login key; on success return a new session token.
    pub fn login(&self, user: &str, auth: &[u8]) -> Option<String> {
        let stored = keys::from_hex(&self.read_user(user)?.auth_hash)?;
        let given = keys::auth_hash(&AuthKey(auth.try_into().ok()?));
        // Compare without an early exit, so timing doesn't leak how much matched.
        let same = stored.len() == given.len()
            && stored
                .iter()
                .zip(given)
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0;
        if !same {
            return None;
        }
        let token = keys::to_hex(&random::<32>());
        self.tokens
            .lock()
            .unwrap()
            .insert(token.clone(), user.to_owned());
        Some(token)
    }

    /// The user a session token belongs to. Tokens live in memory: after a server restart
    /// clients simply log in again.
    pub fn user_for(&self, token: &str) -> Option<String> {
        self.tokens.lock().unwrap().get(token).cloned()
    }

    fn note_dir(&self, user: &str, note: &str) -> PathBuf {
        self.dir.join("notes").join(user).join(note)
    }

    fn with_log<T>(
        &self,
        user: &str,
        note: &str,
        f: impl FnOnce(&mut Log) -> io::Result<T>,
    ) -> io::Result<T> {
        if !valid_note_id(note) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad note id"));
        }
        let mut logs = self.logs.lock().unwrap();
        let key = (user.to_owned(), note.to_owned());
        if !logs.contains_key(&key) {
            let path = self.note_dir(user, note).join("records");
            logs.insert(key.clone(), index_log(path)?);
        }
        f(logs.get_mut(&key).unwrap())
    }

    pub fn list(&self, user: &str) -> io::Result<Vec<NoteSummary>> {
        let dir = self.dir.join("notes").join(user);
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(out);
        };
        for entry in entries {
            let id = entry?.file_name().to_string_lossy().into_owned();
            if !valid_note_id(&id) {
                continue;
            }
            let count = self.with_log(user, &id, |log| Ok(log.records.len()))?;
            let deleted = dir.join(&id).join("deleted").exists();
            out.push(NoteSummary { id, count, deleted });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// Append records not already present (deduplicated by hash). Editing a deleted note
    /// brings it back. Returns (record count afterwards, records newly accepted).
    pub fn push(&self, user: &str, note: &str, records: &[Vec<u8>]) -> io::Result<(usize, usize)> {
        let (count, accepted) = self.with_log(user, note, |log| {
            let before = log.records.len();
            fs::create_dir_all(log.path.parent().unwrap())?;
            let mut f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log.path)?;
            let mut end = f.seek(SeekFrom::End(0))?;
            for rec in records {
                let hash: [u8; 32] = Sha256::digest(rec).into();
                if !log.hashes.insert(hash) {
                    continue;
                }
                f.write_all(&(rec.len() as u32).to_le_bytes())?;
                f.write_all(rec)?;
                log.records.push((end + 4, rec.len() as u32));
                end += 4 + rec.len() as u64;
            }
            f.sync_data()?;
            Ok((log.records.len(), log.records.len() - before))
        })?;
        if !records.is_empty() {
            let _ = fs::remove_file(self.note_dir(user, note).join("deleted"));
        }
        Ok((count, accepted))
    }

    /// Records after index `after`, up to roughly `max_bytes` (at least one).
    pub fn pull(
        &self,
        user: &str,
        note: &str,
        after: usize,
        max_bytes: usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        self.with_log(user, note, |log| {
            let mut out = Vec::new();
            let mut size = 0;
            let Ok(mut f) = File::open(&log.path) else {
                return Ok(out);
            };
            for &(offset, len) in log.records.iter().skip(after) {
                if !out.is_empty() && size + len as usize > max_bytes {
                    break;
                }
                let mut body = vec![0u8; len as usize];
                f.seek(SeekFrom::Start(offset))?;
                f.read_exact(&mut body)?;
                size += body.len();
                out.push(body);
            }
            Ok(out)
        })
    }

    /// The wrapped master key of an encrypted account, if it has one.
    pub fn get_key(&self, user: &str) -> Option<Vec<u8>> {
        valid_user(user)
            .then(|| fs::read(self.dir.join("users").join(format!("{user}.key"))).ok())?
    }

    /// Make the account encrypted. Only once, and only while it holds no notes: mixing
    /// plain and encrypted notes in one account is never allowed.
    pub fn set_key(&self, user: &str, wrapped: &[u8]) -> Result<(), KeyRefused> {
        if self.get_key(user).is_some() {
            return Err(KeyRefused::AlreadySet);
        }
        if !self
            .list(user)
            .map_err(|e| KeyRefused::Io(e.to_string()))?
            .is_empty()
        {
            return Err(KeyRefused::HasNotes);
        }
        fs::write(self.dir.join("users").join(format!("{user}.key")), wrapped)
            .map_err(|e| KeyRefused::Io(e.to_string()))
    }

    pub fn delete(&self, user: &str, note: &str) -> io::Result<()> {
        if !valid_note_id(note) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad note id"));
        }
        let dir = self.note_dir(user, note);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("deleted"), b"")
    }

    fn blob_path(&self, user: &str, hash: &str) -> Option<PathBuf> {
        let ok = hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        ok.then(|| self.dir.join("blobs").join(user).join(hash))
    }

    pub fn has_blob(&self, user: &str, hash: &str) -> bool {
        self.blob_path(user, hash).is_some_and(|p| p.exists())
    }

    pub fn get_blob(&self, user: &str, hash: &str) -> Option<Vec<u8>> {
        fs::read(self.blob_path(user, hash)?).ok()
    }

    /// Store a blob under its ID. Not checked against its contents: on encrypted accounts
    /// the bytes are ciphertext and the ID an HMAC. Clients verify what they download.
    /// A blob that already exists is kept (IDs are content-derived).
    pub fn put_blob(&self, user: &str, hash: &str, data: &[u8]) -> Result<(), String> {
        let path = self.blob_path(user, hash).ok_or("bad blob id")?;
        if path.exists() {
            return Ok(());
        }
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, data)
            .and_then(|_| fs::rename(&tmp, &path))
            .map_err(|e| e.to_string())
    }
}

/// Read a record log's index. A torn final frame (crash mid-append) is cut off.
fn index_log(path: PathBuf) -> io::Result<Log> {
    let mut log = Log {
        path,
        records: Vec::new(),
        hashes: HashSet::new(),
    };
    let Ok(bytes) = fs::read(&log.path) else {
        return Ok(log);
    };
    let mut pos = 0usize;
    while pos + 4 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        if len > MAX_RECORD || pos + 4 + len > bytes.len() {
            break;
        }
        let body = &bytes[pos + 4..pos + 4 + len];
        log.hashes.insert(Sha256::digest(body).into());
        log.records.push(((pos + 4) as u64, len as u32));
        pos += 4 + len;
    }
    if pos < bytes.len() {
        OpenOptions::new()
            .write(true)
            .open(&log.path)?
            .set_len(pos as u64)?;
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("mara-server-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::open(dir).unwrap()
    }

    #[test]
    fn login_needs_the_right_key() {
        let s = temp_store("login");
        s.set_user("alice", "hunter22hunter").unwrap();
        let salt = s.salt("alice");
        let good = keys::derive_auth("hunter22hunter", &salt).unwrap();
        let bad = keys::derive_auth("wrong password", &salt).unwrap();
        let token = s.login("alice", &good.0).expect("right key logs in");
        assert_eq!(s.user_for(&token).as_deref(), Some("alice"));
        assert!(s.login("alice", &bad.0).is_none());
        assert!(s.login("nobody", &good.0).is_none());
        assert!(s.login("alice", b"short").is_none());
        // Unknown users get a stable fake salt (doesn't reveal which accounts exist).
        assert_eq!(s.salt("nobody"), s.salt("nobody"));
        assert_eq!(s.salt("nobody").len(), SALT_LEN);
    }

    #[test]
    fn push_dedupes_and_pull_pages() {
        let s = temp_store("push");
        let recs: Vec<Vec<u8>> = vec![b"one".to_vec(), b"two".to_vec(), b"three".to_vec()];
        assert_eq!(s.push("alice", "n1", &recs).unwrap(), (3, 3));
        assert_eq!(
            s.push("alice", "n1", &recs[1..]).unwrap(),
            (3, 0),
            "re-sent records are ignored"
        );
        assert_eq!(s.pull("alice", "n1", 0, usize::MAX).unwrap(), recs);
        assert_eq!(
            s.pull("alice", "n1", 2, usize::MAX).unwrap(),
            vec![b"three".to_vec()]
        );
        assert_eq!(
            s.pull("alice", "n1", 0, 1).unwrap().len(),
            1,
            "size cap still returns one"
        );
        assert!(
            s.pull("bob", "n1", 0, usize::MAX).unwrap().is_empty(),
            "users are separate"
        );
        // A fresh store (server restart) re-indexes the log from disk.
        let again = Store::open(&s.dir).unwrap();
        assert_eq!(again.pull("alice", "n1", 0, usize::MAX).unwrap(), recs);
        assert!(s.push("alice", "../x", &recs).is_err());
    }

    #[test]
    fn torn_log_tail_is_cut() {
        let s = temp_store("torn");
        s.push("alice", "n1", &[b"good".to_vec()]).unwrap();
        let path = s.note_dir("alice", "n1").join("records");
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(&[50, 0, 0, 0, 1, 2]).unwrap(); // promises 50 bytes, has 2
        drop(f);
        let again = Store::open(&s.dir).unwrap();
        assert_eq!(
            again.pull("alice", "n1", 0, usize::MAX).unwrap(),
            vec![b"good".to_vec()]
        );
        assert_eq!(
            again.push("alice", "n1", &[b"next".to_vec()]).unwrap(),
            (2, 1)
        );
    }

    #[test]
    fn delete_and_resurrect() {
        let s = temp_store("delete");
        s.push("alice", "n1", &[b"a".to_vec()]).unwrap();
        s.delete("alice", "n1").unwrap();
        assert!(s.list("alice").unwrap()[0].deleted);
        s.push("alice", "n1", &[b"b".to_vec()]).unwrap();
        assert!(
            !s.list("alice").unwrap()[0].deleted,
            "an edit brings it back"
        );
    }

    #[test]
    fn blobs_are_stored_once_and_per_user() {
        let s = temp_store("blobs");
        let id = keys::to_hex(&Sha256::digest(b"image bytes"));
        s.put_blob("alice", &id, b"image bytes").unwrap();
        s.put_blob("alice", &id, b"different bytes").unwrap(); // first write wins
        assert_eq!(s.get_blob("alice", &id).unwrap(), b"image bytes");
        assert!(!s.has_blob("bob", &id));
        assert!(s.put_blob("alice", "../../etc", b"x").is_err());
    }

    #[test]
    fn master_key_only_on_an_empty_account_and_only_once() {
        let s = temp_store("keys");
        assert_eq!(s.get_key("alice"), None);
        s.set_key("alice", b"wrapped").unwrap();
        assert_eq!(s.get_key("alice").as_deref(), Some(&b"wrapped"[..]));
        assert_eq!(s.set_key("alice", b"again"), Err(KeyRefused::AlreadySet));
        s.push("bob", "n1", &[b"plain note".to_vec()]).unwrap();
        assert_eq!(s.set_key("bob", b"wrapped"), Err(KeyRefused::HasNotes));
        assert_eq!(s.get_key("../alice"), None);
    }
}
