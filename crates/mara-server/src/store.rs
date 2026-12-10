//! The server's disk layout (plan 0005):
//!
//! ```text
//! <data>/secret                         random; makes fake salts for unknown users
//! <data>/config.json, invites.json      settings and invite codes (`config.rs`)
//! <data>/users/<user>.json              {"salt", "auth_hash", "key"?, "recovery"?, "pending"?,
//!                                        "created"?} (hex; Unix seconds)
//! <data>/users/<user>.key               legacy place of "key" (read; moved on next write)
//! <data>/notes/<user>/<note>/records    ["MRL1" · first (u64 LE)] · frames: len (u32 LE) · record
//! <data>/notes/<user>/<note>/deleted    present = note deleted (records freed; until edited again)
//! <data>/blobs/<user>/<sha256>          image bytes; mtime = last upload or report of use
//! ```
//!
//! The server never interprets record contents; Yjs merges them on the devices.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mara_sync::keys::{self, AuthKey, SALT_LEN};
use mara_sync::proto::{MAX_RECORD, valid_note_id, valid_user};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// One account. Written whole (temporary file, then rename), so the salt, login hash and
/// wrapped master key always change together (plan 0008).
#[derive(Serialize, Deserialize, Clone)]
struct UserFile {
    salt: String,
    auth_hash: String,
    /// Encrypted accounts: the master key wrapped with the password's `kek` (opaque here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recovery: Option<Recovery>,
    /// Signed up and waiting for the admin's approval: can't log in yet (plan 0021).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
    /// When the account was made (Unix seconds; 0 for accounts older than this field).
    #[serde(default)]
    created: u64,
    /// Email address, on servers that verify them (plan 0021 step 3b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    email: Option<String>,
    /// Present until the address is verified: the account can't log in meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verify: Option<Verify>,
    /// Devices that signed in before (plan 0027): SHA-256 of each one's device secret, hex,
    /// oldest first. Their logins skip the per-account wait that wrong guesses cause.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    devices: Vec<String>,
}

/// Most remembered devices per account; a new one pushes out the oldest.
const DEVICES_PER_USER: usize = 20;

/// An emailed code being waited for.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Verify {
    /// SHA-256(server secret · user · code), hex: the code can't be read from the file.
    hash: String,
    /// Unix seconds.
    expires: u64,
    tries: u32,
    /// Last code sent (Unix seconds) and how many were sent.
    sent: u64,
    sends: u32,
}

/// How long an emailed code works, how many wrong tries it takes, how many codes an
/// account can ask for, and how long unverified accounts are kept.
const CODE_TTL: u64 = 15 * 60;
const CODE_TRIES: u32 = 5;
const CODE_SENDS: u32 = 5;
const CODE_RESEND_AFTER: u64 = 60;
const UNVERIFIED_TTL: u64 = 24 * 3600;

/// An encrypted account's recovery code: `SHA-256(rauth)` and the master key wrapped with
/// the code's `kek`.
#[derive(Serialize, Deserialize, Clone)]
struct Recovery {
    auth_hash: String,
    key: String,
}

/// A compacted log starts with this, then the number of its first record (u64 LE). As a
/// frame length it would exceed `MAX_RECORD`, so an older log can never start with it.
const LOG_MAGIC: &[u8; 4] = b"MRL1";
const LOG_HEADER: usize = 12;

/// One note's record log, indexed in memory once read. Record numbers never change:
/// compaction replaces records `first..N` with one snapshot numbered `N - 1`.
struct Log {
    /// Cache clock value at last use.
    used: u64,
    path: PathBuf,
    /// Number of the first record in the file (0 until the note is compacted).
    first: usize,
    /// (offset of body, length) per record in the file.
    records: Vec<(u64, u32)>,
    hashes: HashSet<[u8; 32]>,
}

/// Note indexes in memory, bounded by [`CACHE_RECORDS`].
#[derive(Default)]
struct Cache {
    map: HashMap<(String, String), Log>,
    clock: u64,
}

impl Cache {
    /// Drop least recently used indexes (never `keep`) until under the bound.
    fn trim(&mut self, keep: &(String, String), limit: usize) {
        let mut total: usize = self.map.values().map(|l| l.records.len()).sum();
        while total > limit {
            let Some(oldest) = self
                .map
                .iter()
                .filter(|(k, _)| *k != keep)
                .min_by_key(|(_, l)| l.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            total -= self.map.remove(&oldest).map_or(0, |l| l.records.len());
        }
    }
}

impl Log {
    fn count(&self) -> usize {
        self.first + self.records.len()
    }
}

pub struct NoteSummary {
    pub id: String,
    pub count: usize,
    /// Number of the oldest record still kept (records before it were compacted).
    pub first: usize,
    pub deleted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoginRefused {
    /// Wrong username or login key (not told apart).
    Wrong,
    /// Right key; the admin hasn't approved the account yet.
    Pending,
    /// Right key; the email address isn't verified yet.
    Unverified,
}

#[derive(Debug, PartialEq, Eq)]
pub enum VerifyRefused {
    /// Wrong username or login key.
    Unauthorized,
    /// Nothing to verify (already verified, or no such request).
    NotWaiting,
    WrongCode,
    /// Expired, or too many wrong tries: ask for a new code.
    NewCodeNeeded,
    /// A new code was asked for too soon, or too many were sent.
    TooSoon,
    Io(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum SignupRefused {
    Invalid(&'static str),
    Taken,
    /// Another account uses this email address.
    EmailTaken,
    /// The server has as many accounts (or waiting requests) as it takes.
    Full,
    Io(String),
}

/// An account as the admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub user: String,
    pub pending: bool,
    /// Waiting for the emailed code.
    pub unverified: bool,
    pub email: Option<String>,
    pub encrypted: bool,
    pub created: u64,
}

/// A uniformly random 6-digit code.
fn six_digits() -> String {
    loop {
        let n = u32::from_le_bytes(random::<4>());
        // Reject the top sliver, so every code is equally likely.
        if n < 4_294_000_000 {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyRefused {
    AlreadySet,
    HasNotes,
    NotEncrypted,
    Io(String),
}

/// How a password change proves it's allowed.
pub enum Proof<'a> {
    /// The current password's login key.
    Password(&'a [u8]),
    /// The recovery code's login key.
    Recovery(&'a [u8]),
}

#[derive(Debug, PartialEq, Eq)]
pub enum PasswordRefused {
    /// Wrong proof, or no such account.
    Unauthorized,
    /// Encrypted accounts must send the master key wrapped for the new password; plain
    /// accounts must not send one.
    WrongMode,
    Invalid(&'static str),
    Io(String),
}

/// A logged-in device. Clients log in again by themselves when a token stops working.
struct Session {
    user: String,
    created: Instant,
    used: Instant,
}

/// A session unused this long ends.
const SESSION_IDLE: Duration = Duration::from_secs(24 * 3600);
/// No session outlives this.
const SESSION_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
/// Sessions per account (the oldest is ended) and in all (expired ones are dropped first,
/// then the least recently used).
const SESSIONS_PER_USER: usize = 20;
const SESSIONS_MAX: usize = 100_000;

impl Session {
    fn live(&self, now: Instant) -> bool {
        now.duration_since(self.used) < SESSION_IDLE
            && now.duration_since(self.created) < SESSION_MAX_AGE
    }
}

/// What one account may store (plan 0021, Security 3). Set from the server's settings.
#[derive(Clone, Copy, Debug)]
pub struct Quota {
    pub bytes: u64,
    pub notes: usize,
    pub blobs: usize,
}

impl Default for Quota {
    fn default() -> Self {
        Self {
            bytes: 2 << 30,
            notes: 10_000,
            blobs: 20_000,
        }
    }
}

/// What an account stores now. Counted from disk on first use, then kept up to date.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub bytes: u64,
    pub notes: usize,
    pub blobs: usize,
    /// Deleted notes' markers (no records), capped by [`MAX_TOMBSTONES`].
    pub tombstones: usize,
}

/// Records one note's log may hold. Devices compact at 200 (`engine::COMPACT_AT`), so only
/// a misbehaving client gets near; it bounds the index each cached note keeps in memory.
pub const MAX_RECORDS_PER_NOTE: usize = 20_000;
/// The note-index cache keeps at most this many records in all (about 50 bytes each);
/// least recently used notes are dropped and read again when needed.
const CACHE_RECORDS: usize = 2_000_000;
/// Deleted notes remembered per account; past this the oldest markers go (a device that
/// still has such a note then sends it again: nothing is lost, it may come back).
pub const MAX_TOMBSTONES: usize = 50_000;
/// An image that no device reported in use for this long is deleted (plan 0021 step 3c).
pub const BLOB_GRACE: Duration = Duration::from_secs(30 * 24 * 3600);

fn over_quota(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::QuotaExceeded,
        format!("storage limit reached: {what}"),
    )
}

pub struct Store {
    dir: PathBuf,
    secret: [u8; 32],
    logs: Mutex<Cache>,
    /// Settings (sign-up mode, limits) and invites, re-read when changed on disk.
    pub settings: crate::config::Settings,
    /// Sends mail instead of the SMTP account in the settings (tests).
    pub mailer: Mutex<Option<std::sync::Arc<dyn crate::email::Mailer>>>,
    usage: Mutex<HashMap<String, Usage>>,
    tokens: Mutex<HashMap<String, Session>>,
    /// Held while an account file is read, changed and written.
    users: Mutex<()>,
}

/// Compare without an early exit, so timing doesn't leak how much matched.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Does `auth` hash to `stored_hex`?
fn auth_matches(stored_hex: &str, auth: &[u8]) -> bool {
    let (Some(stored), Ok(auth)) = (keys::from_hex(stored_hex), <[u8; 32]>::try_from(auth)) else {
        return false;
    };
    same(&stored, &keys::auth_hash(&AuthKey(auth)))
}

/// Write a file so readers see either the old or the new contents, never half.
fn write_atomic(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    fs::rename(&tmp, path)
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
        // The data folder holds login hashes, wrapped keys and the server's secret: for
        // the server's user only (plan 0021 review R7).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let secret_path = dir.join("secret");
        let secret = match fs::read(&secret_path) {
            Ok(b) if b.len() == 32 => b.try_into().unwrap(),
            _ => {
                let s = random::<32>();
                fs::write(&secret_path, s)?;
                s
            }
        };
        let dir_for_settings = dir.clone();
        Ok(Self {
            dir,
            secret,
            logs: Mutex::default(),
            settings: crate::config::Settings::open(&dir_for_settings),
            mailer: Mutex::default(),
            usage: Mutex::default(),
            tokens: Mutex::default(),
            users: Mutex::default(),
        })
    }

    /// A single-use code for creating the account `user` (plan 0021): the host names the
    /// account, its owner enters name and code in the app and chooses the password.
    pub fn new_account_code(&self, user: &str) -> Result<String, String> {
        if !valid_user(user) {
            return Err("usernames are 1-32 of a-z, 0-9, _ and -".into());
        }
        if self.user_path(user).exists() {
            return Err(format!("{user} already has an account"));
        }
        self.settings.new_invite(user)
    }

    /// The data folder.
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    fn user_path(&self, user: &str) -> PathBuf {
        self.dir.join("users").join(format!("{user}.json"))
    }

    /// Create an account, or reset a plain account's password (the admin's way to help
    /// someone who forgot it). The password is turned into `auth` exactly as a client does
    /// it, then only `SHA-256(auth)` is stored. An encrypted account is refused: a new
    /// password couldn't open its master key, so its notes would be lost on the server.
    pub fn set_user(&self, user: &str, password: &str) -> Result<(), String> {
        if !valid_user(user) {
            return Err("usernames are 1-32 of a-z, 0-9, _ and -".into());
        }
        let salt = random::<SALT_LEN>();
        let auth = keys::derive_auth(password, &salt)?;
        let _lock = self.users.lock().unwrap();
        if self.get_key(user).is_some() {
            return Err(format!(
                "{user} is an encrypted account: a password set here couldn't open its notes. \
                 Change it in the app, or reset it there with the account's recovery code."
            ));
        }
        self.write_user(
            user,
            &UserFile {
                salt: keys::to_hex(&salt),
                auth_hash: keys::to_hex(&keys::auth_hash(&auth)),
                key: None,
                recovery: None,
                pending: false,
                created: unix_now(),
                email: None,
                verify: None,
                devices: Vec::new(),
            },
        )
        .map_err(|e| e.to_string())
    }

    /// An account made from the app (plan 0021): the device chose the salt and sent the
    /// login key derived from the password, never the password. `pending` accounts wait
    /// for the admin. Refuses taken names and a full server.
    /// With `email`, the account waits for the emailed code (returned, for the caller to
    /// mail) before it can log in.
    pub fn sign_up(
        &self,
        user: &str,
        salt: &[u8],
        auth: &[u8],
        pending: bool,
        email: Option<&str>,
    ) -> Result<Option<String>, SignupRefused> {
        if !valid_user(user) {
            return Err(SignupRefused::Invalid(
                "usernames are 1-32 of a-z, 0-9, _ and -",
            ));
        }
        if salt.len() != SALT_LEN || auth.len() != 32 {
            return Err(SignupRefused::Invalid("bad salt or login key"));
        }
        let config = self.settings.get();
        let _lock = self.users.lock().unwrap();
        self.drop_stale_unverified();
        if self.user_path(user).exists() {
            return Err(SignupRefused::Taken);
        }
        let accounts = self.accounts();
        if let Some(e) = email
            && accounts.iter().any(|a| a.email.as_deref() == Some(e))
        {
            return Err(SignupRefused::EmailTaken);
        }
        if accounts.len() >= config.max_accounts {
            return Err(SignupRefused::Full);
        }
        if pending && accounts.iter().filter(|a| a.pending).count() >= config.max_pending {
            return Err(SignupRefused::Full);
        }
        let auth: [u8; 32] = auth.try_into().expect("checked");
        let now = unix_now();
        let code = email.map(|_| six_digits());
        self.write_user(
            user,
            &UserFile {
                salt: keys::to_hex(salt),
                auth_hash: keys::to_hex(&keys::auth_hash(&AuthKey(auth))),
                key: None,
                recovery: None,
                pending,
                created: now,
                email: email.map(str::to_owned),
                verify: code.as_ref().map(|c| Verify {
                    hash: self.code_hash(user, c),
                    expires: now + CODE_TTL,
                    tries: 0,
                    sent: now,
                    sends: 1,
                }),
                devices: Vec::new(),
            },
        )
        .map_err(|e| SignupRefused::Io(e.to_string()))?;
        Ok(code)
    }

    /// What sends mail now: the test mailer, else the SMTP account, if set up.
    pub fn mail(&self) -> Option<std::sync::Arc<dyn crate::email::Mailer>> {
        if let Some(m) = self.mailer.lock().unwrap().clone() {
            return Some(m);
        }
        self.settings
            .get()
            .smtp
            .map(|s| std::sync::Arc::new(s) as std::sync::Arc<dyn crate::email::Mailer>)
    }

    fn code_hash(&self, user: &str, code: &str) -> String {
        let mut h = Sha256::new();
        h.update(self.secret);
        h.update(user.as_bytes());
        h.update(b"/");
        h.update(code.as_bytes());
        keys::to_hex(&h.finalize())
    }

    /// The emailed code, proven together with the login key (so strangers can't use up
    /// an account's tries). Returns whether the account still waits for approval.
    pub fn verify_email(&self, user: &str, auth: &[u8], code: &str) -> Result<bool, VerifyRefused> {
        let _lock = self.users.lock().unwrap();
        let mut f = self.read_user(user).ok_or(VerifyRefused::Unauthorized)?;
        if !auth_matches(&f.auth_hash, auth) {
            return Err(VerifyRefused::Unauthorized);
        }
        let v = f.verify.as_mut().ok_or(VerifyRefused::NotWaiting)?;
        if unix_now() > v.expires || v.tries >= CODE_TRIES {
            return Err(VerifyRefused::NewCodeNeeded);
        }
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        let given = self.code_hash(user, &code);
        if !same(given.as_bytes(), v.hash.as_bytes()) {
            v.tries += 1;
            let out_of_tries = v.tries >= CODE_TRIES;
            self.write_user(user, &f)
                .map_err(|e| VerifyRefused::Io(e.to_string()))?;
            return Err(if out_of_tries {
                VerifyRefused::NewCodeNeeded
            } else {
                VerifyRefused::WrongCode
            });
        }
        f.verify = None;
        self.write_user(user, &f)
            .map_err(|e| VerifyRefused::Io(e.to_string()))?;
        Ok(f.pending)
    }

    /// A new code for an unverified account (proven by its login key), and its address.
    pub fn new_code(&self, user: &str, auth: &[u8]) -> Result<(String, String), VerifyRefused> {
        let _lock = self.users.lock().unwrap();
        let mut f = self.read_user(user).ok_or(VerifyRefused::Unauthorized)?;
        if !auth_matches(&f.auth_hash, auth) {
            return Err(VerifyRefused::Unauthorized);
        }
        let email = f.email.clone().ok_or(VerifyRefused::NotWaiting)?;
        let now = unix_now();
        let hash_for = |c: &str| self.code_hash(user, c);
        let v = f.verify.as_mut().ok_or(VerifyRefused::NotWaiting)?;
        if v.sends >= CODE_SENDS || now < v.sent + CODE_RESEND_AFTER {
            return Err(VerifyRefused::TooSoon);
        }
        let code = six_digits();
        *v = Verify {
            hash: hash_for(&code),
            expires: now + CODE_TTL,
            tries: 0,
            sent: now,
            sends: v.sends + 1,
        };
        self.write_user(user, &f)
            .map_err(|e| VerifyRefused::Io(e.to_string()))?;
        Ok((code, email))
    }

    /// Delete accounts whose address wasn't verified within a day (they'd hold names).
    /// Called with the users lock held.
    fn drop_stale_unverified(&self) {
        let cutoff = unix_now().saturating_sub(UNVERIFIED_TTL);
        for a in self.accounts() {
            if a.unverified && a.created < cutoff {
                let _ = fs::remove_file(self.user_path(&a.user));
            }
        }
    }

    /// Every account, by name.
    pub fn accounts(&self) -> Vec<Account> {
        let mut out: Vec<Account> = fs::read_dir(self.dir.join("users"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let user = name.strip_suffix(".json")?.to_owned();
                let f = self.read_user(&user)?;
                Some(Account {
                    encrypted: f.key.is_some(),
                    pending: f.pending,
                    unverified: f.verify.is_some(),
                    email: f.email.clone(),
                    created: f.created,
                    user,
                })
            })
            .collect();
        out.sort_by(|a, b| a.user.cmp(&b.user));
        out
    }

    /// Let a pending account log in. False if there's no such pending account.
    pub fn approve(&self, user: &str) -> Result<bool, String> {
        let _lock = self.users.lock().unwrap();
        let Some(mut f) = self.read_user(user).filter(|f| f.pending) else {
            return Ok(false);
        };
        f.pending = false;
        self.write_user(user, &f).map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// Delete an account and everything it stored (also how a request is denied). Its
    /// sessions end at once. False if there was no such account.
    pub fn remove_user(&self, user: &str) -> Result<bool, String> {
        if !valid_user(user) {
            return Ok(false);
        }
        let _lock = self.users.lock().unwrap();
        if !self.user_path(user).exists() {
            return Ok(false);
        }
        fs::remove_file(self.user_path(user)).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(self.legacy_key_path(user));
        self.tokens.lock().unwrap().retain(|_, s| s.user != user);
        {
            let mut cache = self.logs.lock().unwrap();
            cache.map.retain(|(u, _), _| u != user);
            for sub in ["notes", "blobs"] {
                let d = self.dir.join(sub).join(user);
                if d.exists() {
                    fs::remove_dir_all(&d).map_err(|e| e.to_string())?;
                }
            }
        }
        self.usage.lock().unwrap().remove(user);
        if self.settings.get().account_storage.contains_key(user) {
            self.settings.update(|c| {
                c.account_storage.remove(user);
            })?;
        }
        Ok(true)
    }

    fn write_user(&self, user: &str, file: &UserFile) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(file).map_err(io::Error::other)?;
        write_atomic(&self.user_path(user), &json)?;
        // The key now lives in the account file; drop the legacy copy if there was one.
        if file.key.is_some() {
            let _ = fs::remove_file(self.legacy_key_path(user));
        }
        Ok(())
    }

    fn legacy_key_path(&self, user: &str) -> PathBuf {
        self.dir.join("users").join(format!("{user}.key"))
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

    /// Check a login key; on success return a new session token. A pending account is
    /// told so only after the right key (no one else learns it exists).
    pub fn login(&self, user: &str, auth: &[u8]) -> Result<String, LoginRefused> {
        let f = self.read_user(user).ok_or(LoginRefused::Wrong)?;
        if !auth_matches(&f.auth_hash, auth) {
            return Err(LoginRefused::Wrong);
        }
        if f.verify.is_some() {
            return Err(LoginRefused::Unverified);
        }
        if f.pending {
            return Err(LoginRefused::Pending);
        }
        let token = keys::to_hex(&random::<32>());
        let now = Instant::now();
        let mut tokens = self.tokens.lock().unwrap();
        let mine: Vec<(Instant, String)> = tokens
            .iter()
            .filter(|(_, s)| s.user == user)
            .map(|(t, s)| (s.used, t.clone()))
            .collect();
        if mine.len() >= SESSIONS_PER_USER
            && let Some((_, oldest)) = mine.iter().min()
        {
            tokens.remove(oldest);
        }
        if tokens.len() >= SESSIONS_MAX {
            tokens.retain(|_, s| s.live(now));
            while tokens.len() >= SESSIONS_MAX {
                let oldest = tokens
                    .iter()
                    .min_by_key(|(_, s)| s.used)
                    .map(|(t, _)| t.clone());
                tokens.remove(&oldest.unwrap());
            }
        }
        tokens.insert(
            token.clone(),
            Session {
                user: user.to_owned(),
                created: now,
                used: now,
            },
        );
        Ok(token)
    }

    /// The user a session token belongs to. Tokens live in memory: after a server restart
    /// clients simply log in again.
    pub fn user_for(&self, token: &str) -> Option<String> {
        let now = Instant::now();
        let mut tokens = self.tokens.lock().unwrap();
        let session = tokens.get_mut(token)?;
        if !session.live(now) {
            tokens.remove(token);
            return None;
        }
        // A removed account's sessions end, even if it was removed by another process
        // (`mara-server remove-user` beside the running server).
        if !self.user_path(&session.user).exists() {
            tokens.remove(token);
            return None;
        }
        session.used = now;
        Some(session.user.clone())
    }

    /// Did `device` sign in to `user` before (plan 0027)? Only its hash is stored.
    pub fn known_device(&self, user: &str, device: &[u8]) -> bool {
        let hash = Sha256::digest(device);
        self.read_user(user).is_some_and(|f| {
            f.devices
                .iter()
                .filter_map(|d| keys::from_hex(d))
                .any(|d| same(&d, &hash))
        })
    }

    /// After a successful login: the device secret to keep. A device already known keeps
    /// its own; otherwise a new one is made and remembered (the oldest past
    /// [`DEVICES_PER_USER`] is forgotten).
    pub fn remember_device(&self, user: &str, device: Option<&[u8]>) -> io::Result<String> {
        if let Some(d) = device.filter(|d| self.known_device(user, d)) {
            return Ok(keys::to_hex(d));
        }
        let secret = random::<32>();
        let _lock = self.users.lock().unwrap();
        let mut file = self
            .read_user(user)
            .ok_or_else(|| io::Error::other("no such account"))?;
        file.devices.push(keys::to_hex(&Sha256::digest(secret)));
        let extra = file.devices.len().saturating_sub(DEVICES_PER_USER);
        file.devices.drain(..extra);
        self.write_user(user, &file)?;
        Ok(keys::to_hex(&secret))
    }

    /// Set a new password (plan 0008), proven by the current one or the recovery code.
    /// Encrypted accounts send their master key wrapped for the new password, so no note
    /// is re-encrypted. Ends every session of the account: other devices must log in with
    /// the new password.
    pub fn change_password(
        &self,
        user: &str,
        proof: Proof<'_>,
        salt: &[u8],
        auth: &[u8],
        key: Option<&[u8]>,
    ) -> Result<(), PasswordRefused> {
        if salt.len() != SALT_LEN || auth.len() != 32 {
            return Err(PasswordRefused::Invalid("bad salt or login key"));
        }
        if key.is_some_and(|k| k.is_empty() || k.len() > 256) {
            return Err(PasswordRefused::Invalid("bad wrapped key"));
        }
        let _lock = self.users.lock().unwrap();
        let mut file = self.read_user(user).ok_or(PasswordRefused::Unauthorized)?;
        let proven = match proof {
            Proof::Password(a) => auth_matches(&file.auth_hash, a),
            Proof::Recovery(a) => file
                .recovery
                .as_ref()
                .is_some_and(|r| auth_matches(&r.auth_hash, a)),
        };
        if !proven {
            return Err(PasswordRefused::Unauthorized);
        }
        if self.get_key(user).is_some() != key.is_some() {
            return Err(PasswordRefused::WrongMode);
        }
        file.salt = keys::to_hex(salt);
        file.auth_hash = keys::to_hex(&keys::auth_hash(&AuthKey(auth.try_into().unwrap())));
        file.key = key.map(keys::to_hex);
        // A new password forgets every device: each is remembered again at its next login.
        file.devices.clear();
        self.write_user(user, &file)
            .map_err(|e| PasswordRefused::Io(e.to_string()))?;
        self.tokens.lock().unwrap().retain(|_, s| s.user != user);
        Ok(())
    }

    /// Store (or replace) an encrypted account's recovery code: its login key's hash and
    /// the master key wrapped with the code's key.
    pub fn set_recovery(&self, user: &str, rauth: &[u8], wrapped: &[u8]) -> Result<(), KeyRefused> {
        let rauth: [u8; 32] = rauth
            .try_into()
            .map_err(|_| KeyRefused::Io("bad recovery login key".into()))?;
        if wrapped.is_empty() || wrapped.len() > 256 {
            return Err(KeyRefused::Io("bad wrapped key".into()));
        }
        let _lock = self.users.lock().unwrap();
        let mut file = self
            .read_user(user)
            .ok_or_else(|| KeyRefused::Io("no such account".into()))?;
        if file.key.is_none() {
            // Move a legacy key into the file in the same write.
            file.key = self.get_key(user).map(|k| keys::to_hex(&k));
        }
        if file.key.is_none() {
            return Err(KeyRefused::NotEncrypted);
        }
        file.recovery = Some(Recovery {
            auth_hash: keys::to_hex(&keys::auth_hash(&AuthKey(rauth))),
            key: keys::to_hex(wrapped),
        });
        self.write_user(user, &file)
            .map_err(|e| KeyRefused::Io(e.to_string()))
    }

    /// The master key wrapped with the recovery code's key, for a matching recovery login
    /// key. It is useless without the code itself.
    pub fn recovery_key(&self, user: &str, rauth: &[u8]) -> Option<Vec<u8>> {
        let r = self.read_user(user)?.recovery?;
        auth_matches(&r.auth_hash, rauth)
            .then(|| keys::from_hex(&r.key))
            .flatten()
    }

    /// Change the storage limits (saved in config.json).
    pub fn set_quota(&self, quota: Quota, total: Option<u64>) {
        self.settings
            .update(|c| {
                c.quota_bytes = quota.bytes;
                c.quota_notes = quota.notes;
                c.quota_images = quota.blobs;
                c.total_bytes = total;
            })
            .expect("config.json writable");
    }

    /// What `user` stores (counted from disk the first time).
    pub fn usage(&self, user: &str) -> Usage {
        let mut map = self.usage.lock().unwrap();
        *map.entry(user.to_owned())
            .or_insert_with(|| self.count_usage(user))
    }

    /// All accounts together (counts every account not counted yet).
    pub fn total_usage(&self) -> u64 {
        let users: Vec<String> = fs::read_dir(self.dir.join("users"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".json").map(str::to_owned)
            })
            .collect();
        users.iter().map(|u| self.usage(u).bytes).sum()
    }

    fn count_usage(&self, user: &str) -> Usage {
        let mut u = Usage::default();
        let size = |p: PathBuf| fs::metadata(p).map_or(0, |m| m.len());
        for e in fs::read_dir(self.dir.join("notes").join(user))
            .into_iter()
            .flatten()
            .flatten()
        {
            let records = e.path().join("records");
            if records.exists() {
                u.notes += 1;
                u.bytes += size(records);
            } else {
                u.tombstones += 1;
            }
        }
        for e in fs::read_dir(self.dir.join("blobs").join(user))
            .into_iter()
            .flatten()
            .flatten()
        {
            if e.file_name().len() == 64 {
                u.blobs += 1;
                u.bytes += size(e.path());
            }
        }
        u
    }

    /// Refuse a change that would take `user` past a limit: `bytes` more stored, `notes`
    /// and `blobs` more counted. Checked before writing.
    fn check_room(&self, user: &str, bytes: u64, notes: usize, blobs: usize) -> io::Result<()> {
        let config = self.settings.get();
        let q = config.quota();
        let u = self.usage(user);
        if u.bytes + bytes > config.storage_for(user) {
            return Err(over_quota("this account's storage is full"));
        }
        if u.notes + notes > q.notes {
            return Err(over_quota("too many notes on this account"));
        }
        if u.blobs + blobs > q.blobs {
            return Err(over_quota("too many images on this account"));
        }
        let total = config.total_bytes;
        if bytes > 0
            && let Some(limit) = total
            && self.total_usage() + bytes > limit
        {
            return Err(over_quota("the server's storage is full"));
        }
        Ok(())
    }

    /// Record a change in what `user` stores (after it was written).
    fn add_usage(&self, user: &str, bytes: i64, notes: isize, blobs: isize) {
        self.add_usage_tomb(user, bytes, notes, blobs, 0);
    }

    fn add_usage_tomb(&self, user: &str, bytes: i64, notes: isize, blobs: isize, tombs: isize) {
        let current = self.usage(user);
        let mut map = self.usage.lock().unwrap();
        let u = map.entry(user.to_owned()).or_insert(current);
        u.bytes = u.bytes.saturating_add_signed(bytes);
        u.notes = u.notes.saturating_add_signed(notes);
        u.blobs = u.blobs.saturating_add_signed(blobs);
        u.tombstones = u.tombstones.saturating_add_signed(tombs);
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
        let mut cache = self.logs.lock().unwrap();
        let key = (user.to_owned(), note.to_owned());
        if !cache.map.contains_key(&key) {
            let path = self.note_dir(user, note).join("records");
            cache.map.insert(key.clone(), index_log(path)?);
        }
        cache.clock += 1;
        let clock = cache.clock;
        let log = cache.map.get_mut(&key).unwrap();
        log.used = clock;
        let out = f(log);
        cache.trim(&key, CACHE_RECORDS);
        out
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
            let (count, first) = self.with_log(user, &id, |log| Ok((log.count(), log.first)))?;
            let deleted = dir.join(&id).join("deleted").exists();
            if deleted && count > 0 {
                // Deleted before records were freed on delete (older servers).
                self.free_note(user, &id)?;
            }
            let (count, first) = if deleted { (0, 0) } else { (count, first) };
            out.push(NoteSummary {
                id,
                count,
                first,
                deleted,
            });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// Append records not already present (deduplicated by hash). Editing a deleted note
    /// brings it back. Returns (record count afterwards, records newly accepted).
    pub fn push(&self, user: &str, note: &str, records: &[Vec<u8>]) -> io::Result<(usize, usize)> {
        let mut grew = 0u64;
        let mut new_note = false;
        let (count, accepted) = self.with_log(user, note, |log| {
            let before = log.count();
            // What would be new, to check the limits before writing anything.
            let mut seen = HashSet::new();
            let fresh: Vec<&Vec<u8>> = records
                .iter()
                .filter(|r| {
                    let h: [u8; 32] = Sha256::digest(r).into();
                    !log.hashes.contains(&h) && seen.insert(h)
                })
                .collect();
            if fresh.is_empty() {
                return Ok((before, 0));
            }
            if log.records.len() + fresh.len() > MAX_RECORDS_PER_NOTE {
                return Err(over_quota("this note has too many unmerged changes"));
            }
            new_note = !log.path.exists();
            let bytes: u64 = fresh.iter().map(|r| 4 + r.len() as u64).sum();
            self.check_room(user, bytes, new_note as usize, 0)?;
            grew = bytes;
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
            Ok((log.count(), log.count() - before))
        })?;
        if grew > 0 {
            // Editing a deleted note brings it back: its marker is no longer a tombstone.
            let revived = fs::remove_file(self.note_dir(user, note).join("deleted")).is_ok();
            self.add_usage_tomb(user, grew as i64, new_note as isize, 0, -(revived as isize));
        }
        Ok((count, accepted))
    }

    /// Records numbered `after` and up, up to roughly `max_bytes` (at least one), with the
    /// number of the first one returned. That is `after`, unless those records were
    /// compacted: then the reply starts at the snapshot that replaced them.
    pub fn pull(
        &self,
        user: &str,
        note: &str,
        after: usize,
        max_bytes: usize,
    ) -> io::Result<(usize, Vec<Vec<u8>>)> {
        self.with_log(user, note, |log| {
            let mut out = Vec::new();
            let mut size = 0;
            let skip = after.saturating_sub(log.first);
            let first = log.first + skip;
            let Ok(mut f) = File::open(&log.path) else {
                return Ok((first, out));
            };
            for &(offset, len) in log.records.iter().skip(skip) {
                if !out.is_empty() && size + len as usize > max_bytes {
                    break;
                }
                let mut body = vec![0u8; len as usize];
                f.seek(SeekFrom::Start(offset))?;
                f.read_exact(&mut body)?;
                size += body.len();
                out.push(body);
            }
            Ok((first, out))
        })
    }

    /// Replace records `first..upto` with one snapshot record (a device's full state of
    /// the note, which contains all of them), numbered `upto - 1`. Later records are kept.
    /// Returns false, changing nothing, when `upto` no longer fits the log (another device
    /// compacted first, or `upto` is past the end).
    pub fn snapshot(&self, user: &str, note: &str, upto: usize, record: &[u8]) -> io::Result<bool> {
        if record.is_empty() || record.len() > MAX_RECORD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bad snapshot size",
            ));
        }
        self.with_log(user, note, |log| {
            if upto > log.count() || upto < log.first + 2 {
                return Ok(false);
            }
            // Streamed: the kept tail is copied file to file, never held in memory (plan
            // 0021 review R4).
            let old_len = fs::metadata(&log.path)?.len();
            let kept = upto - log.first;
            let tail_start = log.records.get(kept).map_or(old_len, |&(o, _)| o - 4);
            let end = log.records.last().map_or(old_len, |&(o, l)| o + l as u64);
            let new_len = (LOG_HEADER + 4 + record.len()) as u64 + (end - tail_start);
            if new_len > old_len {
                self.check_room(user, new_len - old_len, 0, 0)?;
            }
            let tmp = log.path.with_extension("tmp");
            {
                let mut out = io::BufWriter::new(File::create(&tmp)?);
                out.write_all(LOG_MAGIC)?;
                out.write_all(&((upto - 1) as u64).to_le_bytes())?;
                out.write_all(&(record.len() as u32).to_le_bytes())?;
                out.write_all(record)?;
                let mut old = File::open(&log.path)?;
                old.seek(SeekFrom::Start(tail_start))?;
                io::copy(&mut old.take(end - tail_start), &mut out)?;
                out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
            }
            fs::rename(&tmp, &log.path)?;
            *log = index_log(log.path.clone())?;
            self.add_usage(user, new_len as i64 - old_len as i64, 0, 0);
            Ok(true)
        })
    }

    /// The wrapped master key of an encrypted account, if it has one.
    pub fn get_key(&self, user: &str) -> Option<Vec<u8>> {
        let file = self.read_user(user)?;
        match file.key {
            Some(hex) => keys::from_hex(&hex),
            None => fs::read(self.legacy_key_path(user)).ok(),
        }
    }

    /// Make the account encrypted. Only once, and only while it holds no notes: mixing
    /// plain and encrypted notes in one account is never allowed.
    pub fn set_key(&self, user: &str, wrapped: &[u8]) -> Result<(), KeyRefused> {
        if wrapped.is_empty() || wrapped.len() > 256 {
            return Err(KeyRefused::Io("bad wrapped key".into()));
        }
        let _lock = self.users.lock().unwrap();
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
        let mut file = self
            .read_user(user)
            .ok_or_else(|| KeyRefused::Io("no such account".into()))?;
        file.key = Some(keys::to_hex(wrapped));
        self.write_user(user, &file)
            .map_err(|e| KeyRefused::Io(e.to_string()))
    }

    pub fn delete(&self, user: &str, note: &str) -> io::Result<()> {
        if !valid_note_id(note) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad note id"));
        }
        let dir = self.note_dir(user, note);
        // A note the server never had needs no marker (and making one would let an account
        // create directories without limit).
        if !dir.is_dir() {
            return Ok(());
        }
        self.free_note(user, note)
    }

    /// Mark a note deleted and free its records at once (plan 0021 step 3c). A device that
    /// still edits it sees fewer records than it pulled and sends its whole copy again
    /// (`engine::sync_once`), so freeing early loses nothing.
    fn free_note(&self, user: &str, note: &str) -> io::Result<()> {
        let dir = self.note_dir(user, note);
        let records = dir.join("records");
        {
            // Under the index lock, so no push to this note runs meanwhile.
            let mut cache = self.logs.lock().unwrap();
            let freed = fs::metadata(&records).ok().map(|m| m.len());
            let was_tomb = freed.is_none() && dir.join("deleted").exists();
            fs::write(dir.join("deleted"), b"")?;
            if let Some(len) = freed {
                fs::remove_file(&records)?;
                cache.map.remove(&(user.to_owned(), note.to_owned()));
                drop(cache);
                self.add_usage_tomb(user, -(len as i64), -1, 0, 1);
            } else if !was_tomb {
                drop(cache);
                self.add_usage_tomb(user, 0, 0, 0, 1);
            }
        }
        if self.usage(user).tombstones > MAX_TOMBSTONES {
            self.drop_oldest_tombstones(user, MAX_TOMBSTONES);
        }
        Ok(())
    }

    /// Forget the oldest deleted notes until at most `cap` remain (rare: a full scan, which
    /// also corrects the tracked count).
    fn drop_oldest_tombstones(&self, user: &str, cap: usize) {
        let base = self.dir.join("notes").join(user);
        let mut tombs: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(&base)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| !p.join("records").exists())
            .filter_map(|p| Some((fs::metadata(p.join("deleted")).ok()?.modified().ok()?, p)))
            .collect();
        tombs.sort();
        let extra = tombs.len().saturating_sub(cap);
        let mut left = tombs.len();
        for (_, p) in tombs.into_iter().take(extra) {
            if fs::remove_dir_all(p).is_ok() {
                left -= 1;
            }
        }
        let current = self.usage(user);
        self.usage.lock().unwrap().insert(
            user.to_owned(),
            Usage {
                tombstones: left,
                ..current
            },
        );
    }

    /// A device's report of the images its notes use (plan 0021 step 3c): those are kept
    /// (their time is renewed); images no report named for [`BLOB_GRACE`] are deleted.
    /// Returns the reported images this server doesn't have, so the device sends them.
    /// An upload counts as a report, so an image is never deleted before its note
    /// arrives; and while no device reports, nothing is deleted.
    pub fn blobs_in_use(&self, user: &str, used: &[String]) -> io::Result<Vec<String>> {
        let now = std::time::SystemTime::now();
        let mut missing = Vec::new();
        for hash in used {
            let Some(path) = self.blob_path(user, hash) else {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad blob id"));
            };
            match OpenOptions::new().write(true).open(&path) {
                Ok(f) => f.set_modified(now)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(hash.clone()),
                Err(e) => return Err(e),
            }
        }
        let cutoff = now - BLOB_GRACE;
        let (mut bytes, mut count) = (0i64, 0isize);
        for e in fs::read_dir(self.dir.join("blobs").join(user))
            .into_iter()
            .flatten()
            .flatten()
        {
            let Ok(meta) = e.metadata() else { continue };
            let stale = meta.modified().is_ok_and(|t| t < cutoff);
            // Leftovers of uploads cut off by a crash.
            if e.file_name().len() > 64 && stale {
                let _ = fs::remove_file(e.path());
                continue;
            }
            if e.file_name().len() == 64
                && meta.is_file()
                && stale
                && fs::remove_file(e.path()).is_ok()
            {
                bytes += meta.len() as i64;
                count += 1;
            }
        }
        if count > 0 {
            self.add_usage(user, -bytes, 0, -count);
        }
        Ok(missing)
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
    /// A stored blob's size, without reading it.
    pub fn blob_size(&self, user: &str, hash: &str) -> Option<usize> {
        let meta = fs::metadata(self.blob_path(user, hash)?).ok()?;
        meta.is_file().then_some(meta.len() as usize)
    }

    pub fn put_blob(&self, user: &str, hash: &str, data: &[u8]) -> io::Result<()> {
        let path = self
            .blob_path(user, hash)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad blob id"))?;
        if path.exists() {
            return Ok(());
        }
        // Plain accounts name images by their SHA-256: check it, so a damaged upload is
        // refused instead of stored for good. (Encrypted ones can't be checked here; the
        // devices check what they download.)
        if self.get_key(user).is_none() && keys::to_hex(&Sha256::digest(data)) != hash {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "image doesn't match its id",
            ));
        }
        self.check_room(user, data.len() as u64, 0, 1)?;
        fs::create_dir_all(path.parent().unwrap())?;
        // A name of its own: two uploads of the same image at once mustn't share a
        // temporary file (plan 0021 review R5).
        let tmp = path.with_extension(format!("tmp-{}", keys::to_hex(&random::<8>())));
        fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, &path))?;
        self.add_usage(user, data.len() as i64, 0, 1);
        Ok(())
    }
}

/// Read a record log's index. A torn final frame (crash mid-append) is cut off.
fn index_log(path: PathBuf) -> io::Result<Log> {
    let mut log = Log {
        used: 0,
        path,
        first: 0,
        records: Vec::new(),
        hashes: HashSet::new(),
    };
    let Ok(f) = File::open(&log.path) else {
        return Ok(log);
    };
    // Streamed: one record in memory at a time, not the whole log (plan 0021 review R4).
    let size = f.metadata()?.len();
    let mut r = io::BufReader::new(f);
    let mut pos = 0u64;
    let mut head = [0u8; LOG_HEADER];
    if size >= LOG_HEADER as u64 {
        r.read_exact(&mut head)?;
        if head[..4] == *LOG_MAGIC {
            log.first = u64::from_le_bytes(head[4..].try_into().unwrap()) as usize;
            pos = LOG_HEADER as u64;
        } else {
            r.seek(SeekFrom::Start(0))?;
        }
    }
    let mut body = Vec::new();
    while pos + 4 <= size {
        let mut len = [0u8; 4];
        r.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if len > MAX_RECORD || pos + 4 + len as u64 > size {
            break;
        }
        body.resize(len, 0);
        r.read_exact(&mut body)?;
        log.hashes.insert(Sha256::digest(&body).into());
        log.records.push((pos + 4, len as u32));
        pos += 4 + len as u64;
    }
    if pos < size {
        OpenOptions::new()
            .write(true)
            .open(&log.path)?
            .set_len(pos)?;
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
        assert!(s.login("alice", &bad.0).is_err());
        assert!(s.login("nobody", &good.0).is_err());
        assert!(s.login("alice", b"short").is_err());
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
        assert_eq!(
            s.pull("alice", "n1", 0, usize::MAX).unwrap(),
            (0, recs.clone())
        );
        assert_eq!(
            s.pull("alice", "n1", 2, usize::MAX).unwrap(),
            (2, vec![b"three".to_vec()])
        );
        assert_eq!(
            s.pull("alice", "n1", 0, 1).unwrap().1.len(),
            1,
            "size cap still returns one"
        );
        assert!(
            s.pull("bob", "n1", 0, usize::MAX).unwrap().1.is_empty(),
            "users are separate"
        );
        // A fresh store (server restart) re-indexes the log from disk.
        let again = Store::open(&s.dir).unwrap();
        assert_eq!(
            again.pull("alice", "n1", 0, usize::MAX).unwrap(),
            (0, recs.clone())
        );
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
            again.pull("alice", "n1", 0, usize::MAX).unwrap().1,
            vec![b"good".to_vec()]
        );
        assert_eq!(
            again.push("alice", "n1", &[b"next".to_vec()]).unwrap(),
            (2, 1)
        );
    }

    fn sha(data: &[u8]) -> String {
        keys::to_hex(&Sha256::digest(data))
    }

    #[test]
    fn plain_images_must_match_their_id_and_uploads_dont_collide() {
        let s = temp_store("blob-check");
        assert_eq!(
            s.put_blob("alice", &sha(b"real"), b"fake")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        // The same image uploaded from several threads at once is stored intact.
        let id = sha(&[9u8; 1 << 20]);
        std::thread::scope(|t| {
            for _ in 0..8 {
                t.spawn(|| s.put_blob("alice", &id, &[9u8; 1 << 20]).unwrap());
            }
        });
        assert_eq!(sha(&s.get_blob("alice", &id).unwrap()), id);
    }

    #[test]
    fn quotas_refuse_before_writing_and_usage_matches_disk() {
        let s = temp_store("quota");
        s.set_quota(
            Quota {
                bytes: 100,
                notes: 2,
                blobs: 1,
            },
            None,
        );
        s.push("alice", "n1", &[vec![1; 40]]).unwrap();
        // 44 stored; 60 more would make 108 > 100: refused, nothing written.
        let e = s.push("alice", "n1", &[vec![2; 56]]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::QuotaExceeded);
        assert_eq!(s.pull("alice", "n1", 0, 1 << 20).unwrap().1.len(), 1);
        s.push("alice", "n2", &[b"x".to_vec()]).unwrap();
        let e = s.push("alice", "n3", &[b"y".to_vec()]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::QuotaExceeded, "third note");
        assert!(!s.note_dir("alice", "n3").exists());
        let blob = sha(b"img");
        s.put_blob("alice", &blob, b"img").unwrap();
        let other = sha(b"i");
        assert!(s.put_blob("alice", &other, b"i").is_err(), "second image");
        // Resending what's stored costs nothing.
        s.push("alice", "n1", &[vec![1; 40]]).unwrap();
        s.put_blob("alice", &blob, b"img").unwrap();
        let tracked = s.usage("alice");
        assert_eq!(tracked, s.count_usage("alice"));
        assert_eq!(
            tracked,
            Usage {
                bytes: 44 + 5 + 3,
                notes: 2,
                blobs: 1,
                tombstones: 0
            }
        );
    }

    #[test]
    fn an_account_can_have_its_own_storage_limit() {
        let s = temp_store("own-quota");
        s.set_quota(
            Quota {
                bytes: 100,
                ..Quota::default()
            },
            None,
        );
        s.settings
            .update(|c| {
                c.account_storage.insert("bob".into(), 200);
            })
            .unwrap();
        // alice keeps the server's 100; bob may store 200.
        assert!(s.push("alice", "n1", &[vec![0; 150]]).is_err());
        s.push("bob", "n1", &[vec![0; 150]]).unwrap();
        assert!(s.push("bob", "n2", &[vec![0; 60]]).is_err());
    }

    #[test]
    fn server_wide_limit_counts_all_accounts() {
        let s = temp_store("total");
        s.set_user("alice", "password one").unwrap();
        s.set_user("bob", "password two").unwrap();
        s.set_quota(Quota::default(), Some(100));
        s.push("alice", "n1", &[vec![0; 60]]).unwrap();
        let e = s.push("bob", "n1", &[vec![0; 60]]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::QuotaExceeded);
    }

    #[test]
    fn deleting_an_unknown_note_creates_nothing() {
        let s = temp_store("unknown-delete");
        s.delete("alice", "neverseen").unwrap();
        assert!(!s.dir.join("notes").exists());
        assert_eq!(s.usage("alice").notes, 0);
    }

    #[test]
    fn note_record_count_is_capped() {
        let s = temp_store("records-cap");
        let many: Vec<Vec<u8>> = (0..MAX_RECORDS_PER_NOTE as u32)
            .map(|i| i.to_le_bytes().to_vec())
            .collect();
        s.push("alice", "n1", &many).unwrap();
        let e = s.push("alice", "n1", &[b"one more".to_vec()]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::QuotaExceeded);
    }

    #[test]
    fn index_cache_drops_least_recently_used() {
        let s = temp_store("cache");
        for n in ["a1", "a2", "a3"] {
            s.push("alice", n, &[n.as_bytes().to_vec(), b"x".to_vec()])
                .unwrap();
        }
        let mut cache = s.logs.lock().unwrap();
        let keep = ("alice".to_owned(), "a1".to_owned());
        cache.map.get_mut(&keep).unwrap().used = 0; // oldest, but in use: kept
        cache.trim(&keep, 4);
        assert_eq!(cache.map.len(), 2);
        assert!(cache.map.contains_key(&keep));
        assert!(
            !cache
                .map
                .contains_key(&("alice".to_owned(), "a2".to_owned()))
        );
    }

    #[test]
    fn deleting_frees_records_and_an_edit_brings_the_note_back() {
        let s = temp_store("free");
        s.push("alice", "n1", &[vec![7; 100], vec![8; 100]])
            .unwrap();
        s.delete("alice", "n1").unwrap();
        let n = &s.list("alice").unwrap()[0];
        assert!(n.deleted && n.count == 0);
        assert_eq!(
            s.usage("alice"),
            Usage {
                tombstones: 1,
                ..Usage::default()
            }
        );
        assert_eq!(s.usage("alice"), s.count_usage("alice"));
        // A device that kept editing sends its whole copy: the note is back, complete.
        s.push("alice", "n1", &[vec![7; 100], vec![8; 100], vec![9; 10]])
            .unwrap();
        let n = &s.list("alice").unwrap()[0];
        assert!(!n.deleted && n.count == 3);
        assert_eq!(s.usage("alice"), s.count_usage("alice"));
        assert_eq!(s.usage("alice").tombstones, 0);
    }

    #[test]
    fn notes_deleted_by_older_servers_are_freed_when_listed() {
        let s = temp_store("legacy-delete");
        s.push("alice", "n1", &[b"a".to_vec()]).unwrap();
        fs::write(s.note_dir("alice", "n1").join("deleted"), b"").unwrap();
        let n = &s.list("alice").unwrap()[0];
        assert!(n.deleted && n.count == 0);
        assert!(!s.note_dir("alice", "n1").join("records").exists());
    }

    #[test]
    fn unreported_images_are_collected_after_the_grace_period() {
        let s = temp_store("blob-gc");
        let data: [&[u8]; 3] = [b"used", b"unused", b"old but used"];
        let [used, unused, old_used] = data.map(sha);
        for (b, d) in [&used, &unused, &old_used].into_iter().zip(data) {
            s.put_blob("alice", b, d).unwrap();
        }
        let long_ago = std::time::SystemTime::now() - BLOB_GRACE - Duration::from_secs(60);
        for b in [&unused, &old_used] {
            let f = OpenOptions::new()
                .write(true)
                .open(s.blob_path("alice", b).unwrap())
                .unwrap();
            f.set_modified(long_ago).unwrap();
        }
        let missing = "dd".repeat(32);
        let reply = s
            .blobs_in_use("alice", &[used.clone(), old_used.clone(), missing.clone()])
            .unwrap();
        assert_eq!(reply, vec![missing], "used but absent: the device sends it");
        assert!(s.has_blob("alice", &used));
        assert!(s.has_blob("alice", &old_used), "reported: kept and renewed");
        assert!(
            !s.has_blob("alice", &unused),
            "unreported for 30 days: gone"
        );
        assert_eq!(s.usage("alice"), s.count_usage("alice"));
        assert!(s.blobs_in_use("alice", &["../x".into()]).is_err());
    }

    #[test]
    fn oldest_tombstones_go_past_the_cap_and_the_count_is_corrected() {
        let s = temp_store("tombs");
        for n in ["t1", "t2", "t3"] {
            s.push("alice", n, &[b"x".to_vec()]).unwrap();
            s.delete("alice", n).unwrap();
            std::thread::sleep(Duration::from_millis(20)); // distinct marker times
        }
        s.usage.lock().unwrap().get_mut("alice").unwrap().tombstones = 99; // drifted
        s.drop_oldest_tombstones("alice", 2);
        assert!(!s.note_dir("alice", "t1").exists(), "oldest forgotten");
        assert!(s.note_dir("alice", "t2").exists() && s.note_dir("alice", "t3").exists());
        assert_eq!(s.usage("alice"), s.count_usage("alice"));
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
        s.set_user("alice", "hunter22hunter").unwrap();
        s.set_user("bob", "hunter22hunter").unwrap();
        assert_eq!(s.get_key("alice"), None);
        s.set_key("alice", b"wrapped").unwrap();
        assert_eq!(s.get_key("alice").as_deref(), Some(&b"wrapped"[..]));
        assert_eq!(s.set_key("alice", b"again"), Err(KeyRefused::AlreadySet));
        s.push("bob", "n1", &[b"plain note".to_vec()]).unwrap();
        assert_eq!(s.set_key("bob", b"wrapped"), Err(KeyRefused::HasNotes));
        assert_eq!(s.get_key("../alice"), None);
    }

    fn login_key(s: &Store, user: &str, password: &str) -> [u8; 32] {
        keys::derive_auth(password, &s.salt(user)).unwrap().0
    }

    #[test]
    fn password_change_needs_proof_and_ends_sessions() {
        let s = temp_store("password");
        s.set_user("alice", "old password").unwrap();
        let old = login_key(&s, "alice", "old password");
        let token = s.login("alice", &old).unwrap();
        let salt = random::<SALT_LEN>();
        let new = keys::derive_auth("new password", &salt).unwrap().0;
        assert_eq!(
            s.change_password("alice", Proof::Password(&[7; 32]), &salt, &new, None),
            Err(PasswordRefused::Unauthorized)
        );
        assert_eq!(
            s.change_password("nobody", Proof::Password(&old), &salt, &new, None),
            Err(PasswordRefused::Unauthorized)
        );
        assert_eq!(
            s.change_password("alice", Proof::Password(&old), &salt, &new, Some(b"key")),
            Err(PasswordRefused::WrongMode),
            "a plain account has no key to re-wrap"
        );
        s.change_password("alice", Proof::Password(&old), &salt, &new, None)
            .unwrap();
        assert!(s.user_for(&token).is_none(), "old sessions end");
        assert!(s.login("alice", &old).is_err());
        assert!(s.login("alice", &new).is_ok());
        assert_eq!(s.salt("alice"), salt);
    }

    #[test]
    fn encrypted_password_change_replaces_the_wrapped_key() {
        let s = temp_store("password-enc");
        s.set_user("alice", "old password").unwrap();
        // An account encrypted before plan 0008 kept its key in users/<user>.key.
        fs::write(s.legacy_key_path("alice"), b"wrapped-old").unwrap();
        assert_eq!(s.get_key("alice").as_deref(), Some(&b"wrapped-old"[..]));
        let old = login_key(&s, "alice", "old password");
        let salt = random::<SALT_LEN>();
        let new = keys::derive_auth("new password", &salt).unwrap().0;
        assert_eq!(
            s.change_password("alice", Proof::Password(&old), &salt, &new, None),
            Err(PasswordRefused::WrongMode),
            "an encrypted account must re-wrap its key"
        );
        s.change_password(
            "alice",
            Proof::Password(&old),
            &salt,
            &new,
            Some(b"wrapped-new"),
        )
        .unwrap();
        assert_eq!(s.get_key("alice").as_deref(), Some(&b"wrapped-new"[..]));
        assert!(
            !s.legacy_key_path("alice").exists(),
            "moved into the account file"
        );
        assert!(
            s.set_user("alice", "admin reset").is_err(),
            "the admin can't reset an encrypted account (its notes would be lost)"
        );
        assert!(s.login("alice", &new).is_ok());
    }

    #[test]
    fn recovery_code_resets_an_encrypted_password() {
        let s = temp_store("recovery");
        s.set_user("alice", "old password").unwrap();
        s.set_user("bob", "bob password").unwrap();
        s.set_key("alice", b"wrapped-by-password").unwrap();
        assert_eq!(
            s.set_recovery("bob", &[1; 32], b"x"),
            Err(KeyRefused::NotEncrypted)
        );
        s.set_recovery("alice", &[1; 32], b"wrapped-by-code")
            .unwrap();
        assert_eq!(s.recovery_key("alice", &[2; 32]), None);
        assert_eq!(s.recovery_key("bob", &[1; 32]), None);
        assert_eq!(
            s.recovery_key("alice", &[1; 32]).as_deref(),
            Some(&b"wrapped-by-code"[..])
        );
        let salt = random::<SALT_LEN>();
        let new = keys::derive_auth("new password", &salt).unwrap().0;
        assert_eq!(
            s.change_password("alice", Proof::Recovery(&[2; 32]), &salt, &new, Some(b"k")),
            Err(PasswordRefused::Unauthorized)
        );
        s.change_password(
            "alice",
            Proof::Recovery(&[1; 32]),
            &salt,
            &new,
            Some(b"rewrapped"),
        )
        .unwrap();
        assert!(s.login("alice", &new).is_ok());
        assert_eq!(s.get_key("alice").as_deref(), Some(&b"rewrapped"[..]));
        assert!(
            s.recovery_key("alice", &[1; 32]).is_some(),
            "the code keeps working until it's replaced"
        );
    }

    #[test]
    fn snapshot_replaces_old_records_and_keeps_numbers() {
        let s = temp_store("snapshot");
        let recs: Vec<Vec<u8>> = (0..5).map(|i| format!("r{i}").into_bytes()).collect();
        s.push("alice", "n1", &recs).unwrap();
        assert!(!s.snapshot("alice", "n1", 6, b"S").unwrap(), "past the end");
        assert!(
            !s.snapshot("alice", "n1", 1, b"S").unwrap(),
            "nothing to fold"
        );
        assert!(s.snapshot("alice", "n1", 4, b"S0-3").unwrap());
        // Records 0..4 became one snapshot numbered 3; record 4 is untouched.
        assert_eq!(
            s.pull("alice", "n1", 0, usize::MAX).unwrap(),
            (3, vec![b"S0-3".to_vec(), b"r4".to_vec()]),
            "a device that's behind gets the snapshot"
        );
        assert_eq!(
            s.pull("alice", "n1", 4, usize::MAX).unwrap(),
            (4, vec![b"r4".to_vec()]),
            "a device that's ahead never sees it"
        );
        let n = &s.list("alice").unwrap()[0];
        assert_eq!((n.count, n.first), (5, 3));
        assert_eq!(s.push("alice", "n1", &[b"r5".to_vec()]).unwrap(), (6, 1));
        assert_eq!(
            s.push("alice", "n1", &[b"r4".to_vec()]).unwrap(),
            (6, 0),
            "tail still dedupes"
        );
        assert!(
            !s.snapshot("alice", "n1", 4, b"again").unwrap(),
            "already compacted"
        );
        // The header survives a restart, and a second compaction folds the first snapshot.
        let again = Store::open(&s.dir).unwrap();
        assert_eq!(again.pull("alice", "n1", 0, usize::MAX).unwrap().0, 3);
        assert!(again.snapshot("alice", "n1", 6, b"S0-5").unwrap());
        assert_eq!(
            again.pull("alice", "n1", 0, usize::MAX).unwrap(),
            (5, vec![b"S0-5".to_vec()])
        );
        assert_eq!(
            again.push("alice", "n1", &[b"r6".to_vec()]).unwrap(),
            (7, 1)
        );
        assert_eq!(
            Store::open(&s.dir)
                .unwrap()
                .pull("alice", "n1", 6, usize::MAX)
                .unwrap(),
            (6, vec![b"r6".to_vec()])
        );
    }
}
