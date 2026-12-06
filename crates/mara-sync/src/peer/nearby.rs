//! A device's side of nearby sync (plan 0020): its key, its group, pairing by code, and
//! syncing with group members over TLS ([`super::link`]).
//!
//! After the TLS handshake the connecting device says what it wants (one byte):
//!
//! - **Pair**: it sends its name, its group and `HMAC(code, "mara-pair/joiner" · keys)`,
//!   where `keys` are both devices' keys as each saw them in the handshake. The device
//!   showing the code checks it, adds the joiner, and answers with its own
//!   `HMAC(code, "mara-pair/host" · keys)` and the merged group. A device in the middle
//!   would present other keys, so its HMACs wouldn't match unless it knew the code.
//!   The code is 4 characters (~20 bits), works once, for 2 minutes, and 3 wrong tries end
//!   pairing (user's choice over a PAKE: plan 0020 Approach).
//! - **Sync**: refused unless the connecting key is a member. Both sides merge their
//!   groups, then run the notes exchange ([`super::sync_with`] / [`super::serve`]).

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use super::group::{Group, Identity, Key};
use super::link::{self, Configs};
use super::{In, Out};
use crate::engine::{Local, Report};
use crate::keys::{CROCKFORD, to_hex};

const MODE_SYNC: u8 = 1;
const MODE_PAIR: u8 = 2;

const OK: u8 = 1;
const NOT_MEMBER: u8 = 2;
const WRONG_CODE: u8 = 3;
const NOT_PAIRING: u8 = 4;
const BUSY: u8 = 5;

/// Largest message from a device not yet known to be a member (a status, a pairing
/// request with its group list): small, so strangers can't make this device allocate much.
const SMALL_MSG: usize = 1 << 20;

// Message tags, apart from the exchange's own.
const PAIR: u8 = 40;
const PAIRED: u8 = 41;
const GROUP: u8 = 42;
const STATUS: u8 = 43;

/// How long a pairing code works, and how many wrong tries end pairing.
pub const PAIRING_TIME: Duration = Duration::from_secs(120);
const PAIRING_TRIES: u32 = 3;
/// Characters in a pairing code.
pub const CODE_LEN: usize = 4;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A typed code, made canonical: case, spaces and dashes don't matter; I/L read as 1 and
/// O as 0 (Crockford base32, like the recovery code).
pub fn normalize_code(s: &str) -> Option<String> {
    let code: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_uppercase() {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        })
        .collect();
    (code.len() == CODE_LEN && code.bytes().all(|b| CROCKFORD.contains(&b))).then_some(code)
}

fn new_code() -> Result<String, String> {
    let mut r = [0u8; CODE_LEN];
    getrandom::fill(&mut r).map_err(|e| e.to_string())?;
    Ok(r.iter()
        .map(|b| CROCKFORD[(b & 31) as usize] as char)
        .collect())
}

/// `HMAC(code, role · host key · joiner key)`.
fn proof(code: &str, role: &str, host: &Key, joiner: &Key) -> Hmac<Sha256> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(code.as_bytes()).expect("any key length");
    m.update(role.as_bytes());
    m.update(host);
    m.update(joiner);
    m
}

struct Pairing {
    code: String,
    until: Instant,
    tries: u32,
}

struct Inner {
    id: Identity,
    tls: Configs,
    group: Group,
}

/// What an incoming connection did.
#[derive(Debug)]
pub enum Answered {
    Paired { key: Key, name: String },
    Synced { key: Key, report: Report },
}

/// This device's nearby sync: kept by the app for as long as it runs.
pub struct Nearby {
    dir: PathBuf,
    inner: Mutex<Inner>,
    pairing: Mutex<Option<Pairing>>,
}

impl Nearby {
    /// Open (or set up) nearby sync in `dir`; `name` names this device in a new group.
    pub fn open(dir: &Path, name: &str) -> Result<Self, String> {
        let id = Identity::load_or_create(&dir.join("device.key"))?;
        let mut group = Group::load(&dir.join("group.json"));
        if !group.members.contains_key(&to_hex(&id.public())) {
            group.set(&id.public(), name, now());
            group.save(&dir.join("group.json"))?;
        }
        let tls = Configs::new(&id)?;
        Ok(Self {
            dir: dir.to_owned(),
            inner: Mutex::new(Inner { id, tls, group }),
            pairing: Mutex::new(None),
        })
    }

    fn group_path(&self) -> PathBuf {
        self.dir.join("group.json")
    }

    fn peer_path(&self, key: &Key) -> PathBuf {
        self.dir.join("peers").join(format!("{}.json", to_hex(key)))
    }

    pub fn key(&self) -> Key {
        self.inner.lock().unwrap().id.public()
    }

    pub fn group(&self) -> Group {
        self.inner.lock().unwrap().group.clone()
    }

    /// Other members, by key (hex) and name.
    pub fn others(&self) -> Vec<(String, String)> {
        let inner = self.inner.lock().unwrap();
        let me = to_hex(&inner.id.public());
        inner
            .group
            .active()
            .filter(|(k, _)| **k != me)
            .map(|(k, m)| (k.clone(), m.name.clone()))
            .collect()
    }

    pub fn is_member(&self, key: &Key) -> bool {
        self.inner.lock().unwrap().group.is_member(key)
    }

    fn update_group(&self, f: impl FnOnce(&mut Group, &Key)) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        let me = inner.id.public();
        f(&mut inner.group, &me);
        inner.group.save(&self.group_path())
    }

    pub fn set_name(&self, name: &str) -> Result<(), String> {
        self.update_group(|g, me| g.set(me, name, now()))
    }

    /// Remove another device from the group, on every device it reaches.
    pub fn remove(&self, key_hex: &str) -> Result<(), String> {
        let _ = std::fs::remove_file(self.dir.join("peers").join(format!("{key_hex}.json")));
        self.update_group(|g, _| g.remove(key_hex))
    }

    /// Leave the group: forget it and take a new key, so this device starts afresh (also
    /// what happens when it learns it was removed).
    pub fn leave(&self) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        let name = inner
            .group
            .members
            .get(&to_hex(&inner.id.public()))
            .map_or_else(|| "Device".to_owned(), |m| m.name.clone());
        let _ = std::fs::remove_file(self.dir.join("device.key"));
        let _ = std::fs::remove_dir_all(self.dir.join("peers"));
        let id = Identity::load_or_create(&self.dir.join("device.key"))?;
        let mut group = Group::default();
        group.set(&id.public(), &name, now());
        group.save(&self.group_path())?;
        inner.tls = Configs::new(&id)?;
        inner.id = id;
        inner.group = group;
        Ok(())
    }

    /// Show a new pairing code (replacing any earlier one).
    pub fn start_pairing(&self) -> Result<String, String> {
        let code = new_code()?;
        *self.pairing.lock().unwrap() = Some(Pairing {
            code: code.clone(),
            until: Instant::now() + PAIRING_TIME,
            tries: 0,
        });
        Ok(code)
    }

    pub fn stop_pairing(&self) {
        *self.pairing.lock().unwrap() = None;
    }

    /// The code being shown and how long it still works, if pairing is open.
    pub fn pairing_code(&self) -> Option<(String, Duration)> {
        let mut p = self.pairing.lock().unwrap();
        let now = Instant::now();
        if p.as_ref().is_some_and(|p| now > p.until) {
            *p = None;
        }
        p.as_ref().map(|p| (p.code.clone(), p.until - now))
    }

    /* ------------------------------------------------------- connecting --- */

    fn tls(&self) -> Configs {
        let inner = self.inner.lock().unwrap();
        Configs {
            server: inner.tls.server.clone(),
            client: inner.tls.client.clone(),
        }
    }

    /// Exchange groups with a member; `Err` if either side was removed.
    fn swap_groups(
        &self,
        s: &mut (impl std::io::Read + std::io::Write),
        driver: bool,
        peer: &Key,
    ) -> Result<(), String> {
        let mine = serde_json::to_vec(&self.group()).map_err(|e| e.to_string())?;
        let theirs = if driver {
            Out::new(GROUP).bytes(&mine).send(s)?;
            In::expect(s, GROUP)?.bytes()?
        } else {
            let t = In::expect(s, GROUP)?.bytes()?;
            Out::new(GROUP).bytes(&mine).send(s)?;
            t
        };
        let theirs: Group = serde_json::from_slice(&theirs).map_err(|_| "bad group list")?;
        let me = self.key();
        self.update_group(|g, _| g.merge(&theirs))?;
        let g = self.group();
        if g.is_removed(&me) {
            self.leave()?;
            return Err("this device was removed from your group of devices".into());
        }
        if !g.is_member(peer) {
            return Err("that device was removed from your group".into());
        }
        Ok(())
    }

    /// Sync with the device at `tcp`, which must be a member (and `want`, if given: an
    /// address can be stale or forged). `lock` is called only once the peer is verified,
    /// right before notes are exchanged (plan 0021 review R2). Returns the peer's key and
    /// what changed here.
    pub fn sync<L: Local, G>(
        &self,
        local: &L,
        want: Option<&Key>,
        lock: impl FnOnce() -> Option<G>,
        tcp: TcpStream,
    ) -> Result<(Key, Report), String> {
        let (mut s, peer) = link::connect(&self.tls(), tcp)?;
        if want.is_some_and(|w| *w != peer) {
            return Err("a different device answered at that address".into());
        }
        if !self.is_member(&peer) {
            return Err("that device isn't paired with this one".into());
        }
        let Some(_guard) = lock() else {
            return Err("busy".into());
        };
        Out::new(STATUS).u32(MODE_SYNC as usize).send(&mut s)?;
        match In::expect_max(&mut s, STATUS, SMALL_MSG)?.u32()? as u8 {
            OK => {}
            NOT_MEMBER => return Err("the other device doesn't know this one (pair again)".into()),
            BUSY => return Err("the other device is busy; trying again soon".into()),
            other => return Err(format!("the other device refused ({other})")),
        }
        self.swap_groups(&mut s, true, &peer)?;
        let report = super::sync_with(local, &mut s, &self.peer_path(&peer))?;
        Ok((peer, report))
    }

    /// Join the group of the device at `tcp`, which shows `code`. Returns its key and name.
    pub fn join(&self, tcp: TcpStream, code: &str) -> Result<(Key, String), String> {
        let code = normalize_code(code)
            .ok_or_else(|| format!("a pairing code is {CODE_LEN} letters or digits"))?;
        let (mut s, host) = link::connect(&self.tls(), tcp)?;
        let me = self.key();
        Out::new(STATUS).u32(MODE_PAIR as usize).send(&mut s)?;
        let group = serde_json::to_vec(&self.group()).map_err(|e| e.to_string())?;
        let mac = proof(&code, "mara-pair/joiner", &host, &me)
            .finalize()
            .into_bytes();
        Out::new(PAIR).bytes(&mac).bytes(&group).send(&mut s)?;
        let mut m = In::recv_max(&mut s, SMALL_MSG)?;
        if m.tag() == STATUS {
            return Err(match m.u32()? as u8 {
                WRONG_CODE => "wrong code".to_owned(),
                NOT_PAIRING => "the other device isn't showing a pairing code".to_owned(),
                other => format!("the other device refused ({other})"),
            });
        }
        if m.tag() != PAIRED {
            return Err("unexpected answer to pairing".into());
        }
        let their_mac = m.bytes()?;
        proof(&code, "mara-pair/host", &host, &me)
            .verify_slice(&their_mac)
            .map_err(|_| "the other device didn't prove it knows the code".to_owned())?;
        let theirs: Group = serde_json::from_slice(&m.bytes()?).map_err(|_| "bad group list")?;
        self.update_group(|g, _| g.merge(&theirs))?;
        // Removed keys stay removed everywhere: a removed device starts afresh instead.
        if self.group().is_removed(&me) {
            self.leave()?;
            return Err("this device had been removed from the group: pair it again".into());
        }
        let name = self
            .group()
            .members
            .get(&to_hex(&host))
            .map_or_else(|| "device".to_owned(), |m| m.name.clone());
        Ok((host, name))
    }

    /// Answer a connection from another device: a pairing (while a code is shown) or a
    /// sync with a member. `lock` is called only once the peer is known to be a member,
    /// right before notes are exchanged: strangers never hold it (plan 0021 review R2);
    /// `None` (busy) sends the peer away to try again later.
    pub fn answer<L: Local, G>(
        &self,
        local: &L,
        lock: impl FnOnce() -> Option<G>,
        tcp: TcpStream,
    ) -> Result<Answered, String> {
        let (mut s, peer) = link::accept(&self.tls(), tcp)?;
        let mode = In::expect_max(&mut s, STATUS, SMALL_MSG)?.u32()? as u8;
        match mode {
            MODE_SYNC => {
                if !self.is_member(&peer) {
                    Out::new(STATUS).u32(NOT_MEMBER as usize).send(&mut s)?;
                    return Err("an unpaired device tried to sync".into());
                }
                let Some(_guard) = lock() else {
                    Out::new(STATUS).u32(BUSY as usize).send(&mut s)?;
                    return Err("busy".into());
                };
                Out::new(STATUS).u32(OK as usize).send(&mut s)?;
                self.swap_groups(&mut s, false, &peer)?;
                let report = super::serve(local, &mut s, &self.peer_path(&peer))?;
                Ok(Answered::Synced { key: peer, report })
            }
            MODE_PAIR => self.host_pairing(&mut s, peer),
            other => Err(format!("unknown request {other}")),
        }
    }

    fn host_pairing(
        &self,
        s: &mut (impl std::io::Read + std::io::Write),
        joiner: Key,
    ) -> Result<Answered, String> {
        let mut m = In::expect_max(s, PAIR, SMALL_MSG)?;
        let mac = m.bytes()?;
        let theirs: Group = serde_json::from_slice(&m.bytes()?).map_err(|_| "bad group list")?;
        let me = self.key();
        let code = {
            let mut p = self.pairing.lock().unwrap();
            let open = p.as_ref().is_some_and(|p| Instant::now() <= p.until);
            let Some(pairing) = p.as_mut().filter(|_| open) else {
                *p = None;
                drop(p);
                Out::new(STATUS).u32(NOT_PAIRING as usize).send(s)?;
                return Err("a device tried to pair while no code was shown".into());
            };
            if proof(&pairing.code, "mara-pair/joiner", &me, &joiner)
                .verify_slice(&mac)
                .is_err()
            {
                pairing.tries += 1;
                if pairing.tries >= PAIRING_TRIES {
                    *p = None;
                }
                drop(p);
                Out::new(STATUS).u32(WRONG_CODE as usize).send(s)?;
                return Err("a device tried to pair with a wrong code".into());
            }
            // A code works once.
            p.take().expect("checked above").code
        };
        self.update_group(|g, _| {
            g.merge(&theirs);
            if !g.members.contains_key(&to_hex(&joiner)) {
                g.set(&joiner, "Device", now());
            }
        })?;
        let group = serde_json::to_vec(&self.group()).map_err(|e| e.to_string())?;
        let mac = proof(&code, "mara-pair/host", &me, &joiner)
            .finalize()
            .into_bytes();
        Out::new(PAIRED).bytes(&mac).bytes(&group).send(s)?;
        let name = self.group().members[&to_hex(&joiner)].name.clone();
        Ok(Answered::Paired { key: joiner, name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_short_and_forgiving() {
        let c = new_code().unwrap();
        assert_eq!(c.len(), CODE_LEN);
        assert_eq!(normalize_code(&c).as_deref(), Some(c.as_str()));
        assert_eq!(normalize_code("k7-qm").as_deref(), Some("K7QM"));
        assert_eq!(normalize_code("o1 lI").as_deref(), Some("0111"));
        assert_eq!(normalize_code("K7Q"), None);
        assert_eq!(normalize_code("K7QU"), None); // U isn't in the alphabet
    }
}
