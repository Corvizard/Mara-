//! Server settings and invites (plan 0021 step 3), in the data folder:
//!
//! ```text
//! <data>/config.json     sign-up mode, limits, public address, ports (written by the admin)
//! <data>/invites.json    single-use invite codes, stored hashed
//! ```
//!
//! Both are re-read when they change on disk, so `mara-server` commands run beside a live
//! server (and later the admin page) take effect without a restart.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::store::{Quota, random};
use mara_sync::keys::{self, to_hex};

/// Who may create an account from the app.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Signup {
    /// Anyone; the account works at once.
    Open,
    /// Anyone may ask; the admin approves (the default).
    #[default]
    Request,
    /// Only with an invite code from the admin.
    Invite,
}

impl std::str::FromStr for Signup {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "open" => Ok(Self::Open),
            "request" => Ok(Self::Request),
            "invite" => Ok(Self::Invite),
            _ => Err("sign-up mode is open, request or invite".into()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub signup: Signup,
    /// Most accounts the server holds (pending ones included), so sign-ups can't grow
    /// without end even on an open server.
    pub max_accounts: usize,
    /// Most sign-ups waiting for approval at once.
    pub max_pending: usize,
    pub quota_bytes: u64,
    pub quota_notes: usize,
    pub quota_images: usize,
    /// Accounts with their own storage limit in bytes, instead of `quota_bytes` (admin page).
    pub account_storage: BTreeMap<String, u64>,
    /// All accounts together, in bytes (none: no limit beyond the disk).
    pub total_bytes: Option<u64>,
    /// The public address (domain or IP) for HTTPS, once set up.
    pub address: Option<String>,
    /// Sign-ups need an email address, verified by an emailed code (plan 0021 step 3b).
    pub email_verification: bool,
    /// The outgoing mail account for those codes.
    pub smtp: Option<crate::email::Smtp>,
    /// The ports `serve` listens on, unless a flag says otherwise. Changes apply at the next
    /// start.
    pub ports: Ports,
    /// A move of the data folder to do at the next start (plan 0023), and why the last
    /// one failed.
    pub move_to: Option<String>,
    pub move_error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Ports {
    /// Devices sync here (plain HTTP; on every interface).
    pub devices: u16,
    /// The admin page (this computer only).
    pub admin: u16,
    /// HTTPS for internet access (forward 443 here).
    pub https: u16,
}

impl Default for Ports {
    fn default() -> Self {
        Self {
            devices: 8787,
            admin: 8788,
            https: 8443,
        }
    }
}

impl Ports {
    /// Ports must differ and be non-zero.
    pub fn check(&self) -> Result<(), String> {
        let p = [self.devices, self.admin, self.https];
        if p.contains(&0) {
            return Err("ports are 1-65535".into());
        }
        if p[0] == p[1] || p[0] == p[2] || p[1] == p[2] {
            return Err("the three ports must differ".into());
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        let q = Quota::default();
        Self {
            signup: Signup::default(),
            max_accounts: 100,
            max_pending: 20,
            quota_bytes: q.bytes,
            quota_notes: q.notes,
            quota_images: q.blobs,
            account_storage: BTreeMap::new(),
            total_bytes: None,
            address: None,
            email_verification: false,
            smtp: None,
            ports: Ports::default(),
            move_to: None,
            move_error: None,
        }
    }
}

/// Open sign-up lets strangers fill the disk (100 accounts × 2 GB by default): it needs a
/// limit for all accounts together.
pub const OPEN_NEEDS_TOTAL: &str =
    "open sign-up needs a total storage limit for all accounts: set one under Limits first";

impl Config {
    /// How much `user` may store: its own limit, or the server's.
    pub fn storage_for(&self, user: &str) -> u64 {
        self.account_storage
            .get(user)
            .copied()
            .unwrap_or(self.quota_bytes)
    }

    pub fn quota(&self) -> Quota {
        Quota {
            bytes: self.quota_bytes,
            notes: self.quota_notes,
            blobs: self.quota_images,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Invite {
    /// SHA-256 of the code (hex): a stolen invites.json can't be used.
    hash: String,
    /// The username this code creates (the host chose it). None: older invites, any name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user: Option<String>,
    /// Unix seconds.
    expires: u64,
}

/// How long an invite works.
pub const INVITE_DAYS: u64 = 7;
/// Most invites open at once.
const MAX_INVITES: usize = 100;
/// Characters in an invite code (Crockford base32, 60 bits).
const INVITE_LEN: usize = 12;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A JSON file kept in memory and re-read when its modification time changes.
struct Cached<T> {
    path: PathBuf,
    seen: Option<SystemTime>,
    value: T,
}

impl<T: for<'de> Deserialize<'de> + Default> Cached<T> {
    fn new(path: PathBuf) -> Self {
        let mut c = Self {
            path,
            seen: None,
            value: T::default(),
        };
        c.refresh();
        c
    }

    fn refresh(&mut self) {
        let mtime = fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if mtime != self.seen || mtime.is_none() {
            self.seen = mtime;
            self.value = fs::read(&self.path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
        }
    }
}

/// Write `value` atomically, readable by the server's user only.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("tmp-{}", to_hex(&random::<8>())));
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Settings and invites of one data folder.
pub struct Settings {
    config: Mutex<Cached<Config>>,
    invites: Mutex<Cached<Vec<Invite>>>,
}

impl Settings {
    pub fn open(dir: &Path) -> Self {
        Self {
            config: Mutex::new(Cached::new(dir.join("config.json"))),
            invites: Mutex::new(Cached::new(dir.join("invites.json"))),
        }
    }

    /// The current settings (re-read if the file changed).
    pub fn get(&self) -> Config {
        let mut c = self.config.lock().unwrap();
        c.refresh();
        c.value.clone()
    }

    pub fn update(&self, f: impl FnOnce(&mut Config)) -> Result<Config, String> {
        let mut c = self.config.lock().unwrap();
        c.refresh();
        let mut next = c.value.clone();
        f(&mut next);
        save(&c.path, &next)?;
        c.value = next.clone();
        c.seen = fs::metadata(&c.path).and_then(|m| m.modified()).ok();
        Ok(next)
    }

    /// A new invite code (shown once; only its hash is kept).
    /// A single-use code for creating the account `user` (plan 0021: the host names the
    /// account, its owner sets the password). One open code per name: a new one replaces it.
    pub fn new_invite(&self, user: &str) -> Result<String, String> {
        let mut inv = self.invites.lock().unwrap();
        inv.refresh();
        let t = now();
        inv.value
            .retain(|i| i.expires > t && i.user.as_deref() != Some(user));
        if inv.value.len() >= MAX_INVITES {
            return Err(format!("{MAX_INVITES} invites are open; revoke some first"));
        }
        let bytes = random::<INVITE_LEN>();
        let code: String = bytes
            .iter()
            .map(|b| keys::CROCKFORD[(b & 31) as usize] as char)
            .collect();
        inv.value.push(Invite {
            hash: hash_code(&code),
            user: Some(user.to_owned()),
            expires: t + INVITE_DAYS * 24 * 3600,
        });
        save(&inv.path, &inv.value)?;
        inv.seen = fs::metadata(&inv.path).and_then(|m| m.modified()).ok();
        Ok(format!("{}-{}-{}", &code[..4], &code[4..8], &code[8..]))
    }

    /// Open codes: (short id, expiry in Unix seconds, username). The id is the hash's
    /// start: it names a code for revoking without revealing it.
    pub fn invites(&self) -> Vec<(String, u64, Option<String>)> {
        let mut inv = self.invites.lock().unwrap();
        inv.refresh();
        let t = now();
        inv.value
            .iter()
            .filter(|i| i.expires > t)
            .map(|i| (i.hash[..8].to_owned(), i.expires, i.user.clone()))
            .collect()
    }

    pub fn revoke_invite(&self, id: &str) -> Result<bool, String> {
        let mut inv = self.invites.lock().unwrap();
        inv.refresh();
        let before = inv.value.len();
        inv.value
            .retain(|i| !i.hash.starts_with(id) || id.len() < 8);
        let removed = inv.value.len() != before;
        if removed {
            save(&inv.path, &inv.value)?;
            inv.seen = fs::metadata(&inv.path).and_then(|m| m.modified()).ok();
        }
        Ok(removed)
    }

    /// Whether an open code holds `user` for its owner.
    pub fn reserved(&self, user: &str) -> bool {
        self.invites()
            .iter()
            .any(|(_, _, u)| u.as_deref() == Some(user))
    }

    /// Use up the code for `user`: true if `code` was open for that name (it then works no
    /// more). A code made for another name doesn't match.
    pub fn take_invite(&self, code: &str, user: &str) -> Result<bool, String> {
        let Some(code) = normalize(code) else {
            return Ok(false);
        };
        let h = hash_code(&code);
        let mut inv = self.invites.lock().unwrap();
        inv.refresh();
        let t = now();
        let found = inv.value.iter().position(|i| {
            i.expires > t
                && same(i.hash.as_bytes(), h.as_bytes())
                && i.user.as_deref().is_none_or(|u| u == user)
        });
        let Some(at) = found else {
            return Ok(false);
        };
        inv.value.remove(at);
        save(&inv.path, &inv.value)?;
        inv.seen = fs::metadata(&inv.path).and_then(|m| m.modified()).ok();
        Ok(true)
    }
}

/// A typed code, canonical: case, spaces and dashes don't matter; I/L read as 1, O as 0.
fn normalize(s: &str) -> Option<String> {
    let code: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_uppercase() {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        })
        .collect();
    (code.len() == INVITE_LEN && code.bytes().all(|b| keys::CROCKFORD.contains(&b))).then_some(code)
}

fn hash_code(code: &str) -> String {
    to_hex(&Sha256::digest(format!("mara-invite:{code}")))
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mara-config-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn defaults_then_changes_persist_and_outside_edits_are_seen() {
        let d = dir("persist");
        let s = Settings::open(&d);
        assert_eq!(s.get().signup, Signup::Request);
        s.update(|c| c.signup = Signup::Open).unwrap();
        assert_eq!(Settings::open(&d).get().signup, Signup::Open);
        // Another process (a CLI command) changes the file: the live server sees it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let other = Settings::open(&d);
        other.update(|c| c.signup = Signup::Invite).unwrap();
        assert_eq!(s.get().signup, Signup::Invite);
    }

    #[test]
    fn codes_work_once_for_their_name_and_are_stored_hashed() {
        let d = dir("invites");
        let s = Settings::open(&d);
        let code = s.new_invite("ann").unwrap();
        assert!(
            !fs::read_to_string(d.join("invites.json"))
                .unwrap()
                .contains(&code[..4])
        );
        assert!(s.reserved("ann") && !s.reserved("bob"));
        assert!(!s.take_invite("AAAA-AAAA-AAAA", "ann").unwrap());
        assert!(
            !s.take_invite(&code, "bob").unwrap(),
            "only for its own name"
        );
        assert!(
            s.take_invite(&code.to_lowercase(), "ann").unwrap(),
            "case doesn't matter"
        );
        assert!(!s.take_invite(&code, "ann").unwrap(), "used up");
        assert!(!s.reserved("ann"));
        // A new code for a name replaces the old one.
        let old = s.new_invite("cy").unwrap();
        let new = s.new_invite("cy").unwrap();
        assert_eq!(s.invites().len(), 1);
        assert!(!s.take_invite(&old, "cy").unwrap(), "replaced");
        let (id, _, user) = s.invites()[0].clone();
        assert_eq!(user.as_deref(), Some("cy"));
        assert!(s.revoke_invite(&id).unwrap());
        assert!(!s.take_invite(&new, "cy").unwrap(), "revoked");
    }
}
