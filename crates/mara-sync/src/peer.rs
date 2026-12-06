//! Nearby sync (plan 0020): two devices give each other what the other lacks, directly,
//! with no server. Yjs merges on both sides (ADR 0005), so nothing is lost and it doesn't
//! matter which device edited last.
//!
//! This module is the exchange only. It runs over any byte stream: TLS between paired
//! devices in the app, an in-memory pipe in tests. One side drives ([`sync_with`]), the
//! other answers ([`serve`]); either device can be either. Each side keeps a small state
//! file per peer: for every note both had after their last meeting, both files' versions
//! ([`Local::token`]) at that time.
//!
//! - A note is exchanged only if either side's file changed since the last meeting.
//! - Known to both last time, missing on one side now: it was deleted there, so it is
//!   deleted on the other too, unless the other side changed it since (an edit beats a
//!   delete, as with the server, ADR 0010).
//! - Updates are appended only if they change the note ([`Local::is_news`]); otherwise two
//!   devices would keep sending each other the same deletions.
//!
//! Messages are `length (u32 LE) · tag (u8) · fields`, where fields are fixed-size
//! integers and length-prefixed byte strings. The driver's turns:
//!
//! | driver sends                        | other side answers                           |
//! |-------------------------------------|----------------------------------------------|
//! | `HELLO` version, notes and tokens   | `LIST` version, notes and tokens             |
//! | `WANT` notes to delete there, notes wanted (with state vector) | `HAVE` an update and state vector per note |
//! | `GIVE` updates for the other side   | `NEED` images it lacks                       |
//! | one `BLOB`/`NO_BLOB` per needed image, then `WANT_BLOBS` | one `BLOB`/`NO_BLOB` each, then `DONE` final tokens |
//! | `BYE` final tokens                  | (closes)                                     |

pub mod group;
pub mod link;
mod nearby;

pub use nearby::{Answered, CODE_LEN, Nearby, PAIRING_TIME, normalize_code};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use mara_core::BlobId;
use serde::{Deserialize, Serialize};

use crate::engine::{Local, Report};
use crate::proto::valid_note_id;

/// Protocol version; a peer with another one is refused (update both devices).
pub const VERSION: u8 = 1;
/// Largest message: an image or video (100 MB, ADR 0018) plus room.
const MAX_MSG: usize = 128 << 20;

const HELLO: u8 = 1;
const LIST: u8 = 2;
const WANT: u8 = 3;
const HAVE: u8 = 4;
const GIVE: u8 = 5;
const NEED: u8 = 6;
const BLOB: u8 = 7;
const NO_BLOB: u8 = 8;
const WANT_BLOBS: u8 = 9;
const DONE: u8 = 10;
const BYE: u8 = 11;

/* ---------------------------------------------------------------- wire --- */

struct Out(Vec<u8>);

impl Out {
    fn new(tag: u8) -> Self {
        Out(vec![0, 0, 0, 0, tag])
    }
    fn u32(mut self, v: usize) -> Self {
        self.0.extend_from_slice(&(v as u32).to_le_bytes());
        self
    }
    fn bytes(self, b: &[u8]) -> Self {
        let mut o = self.u32(b.len());
        o.0.extend_from_slice(b);
        o
    }
    fn str(self, s: &str) -> Self {
        self.bytes(s.as_bytes())
    }
    fn send(mut self, w: &mut impl Write) -> Result<(), String> {
        let len = (self.0.len() - 4) as u32;
        self.0[..4].copy_from_slice(&len.to_le_bytes());
        w.write_all(&self.0).and_then(|_| w.flush()).map_err(io)
    }
}

struct In {
    buf: Vec<u8>,
    at: usize,
}

impl In {
    fn recv(r: &mut impl Read) -> Result<Self, String> {
        Self::recv_max(r, MAX_MSG)
    }

    /// A message of at most `max` bytes. Memory grows with the bytes that actually arrive,
    /// so a peer announcing a huge length gains nothing (plan 0021 review R2).
    pub(crate) fn recv_max(r: &mut impl Read, max: usize) -> Result<Self, String> {
        let mut head = [0u8; 4];
        r.read_exact(&mut head).map_err(io)?;
        let len = u32::from_le_bytes(head) as usize;
        if len == 0 || len > max {
            return Err(format!("bad message length {len}"));
        }
        let mut buf = Vec::with_capacity(len.min(64 << 10));
        r.take(len as u64).read_to_end(&mut buf).map_err(io)?;
        if buf.len() != len {
            return Err("connection closed mid-message".into());
        }
        Ok(In { buf, at: 1 })
    }

    pub(crate) fn expect_max(r: &mut impl Read, tag: u8, max: usize) -> Result<Self, String> {
        let m = Self::recv_max(r, max)?;
        if m.tag() != tag {
            return Err(format!("unexpected message {} (wanted {tag})", m.tag()));
        }
        Ok(m)
    }
    fn tag(&self) -> u8 {
        self.buf[0]
    }
    fn expect(r: &mut impl Read, tag: u8) -> Result<Self, String> {
        let m = Self::recv(r)?;
        if m.tag() != tag {
            return Err(format!("unexpected message {} (wanted {tag})", m.tag()));
        }
        Ok(m)
    }
    fn u32(&mut self) -> Result<usize, String> {
        let b = self
            .buf
            .get(self.at..self.at + 4)
            .ok_or("truncated message")?;
        self.at += 4;
        Ok(u32::from_le_bytes(b.try_into().unwrap()) as usize)
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let n = self.u32()?;
        let b = self
            .buf
            .get(self.at..self.at + n)
            .ok_or("truncated message")?;
        self.at += n;
        Ok(b.to_vec())
    }
    fn str(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?).map_err(|_| "bad text".to_owned())
    }
    fn note(&mut self) -> Result<String, String> {
        let id = self.str()?;
        if valid_note_id(&id) {
            Ok(id)
        } else {
            Err(format!("bad note id {id:?}"))
        }
    }
    fn blob_id(&mut self) -> Result<BlobId, String> {
        let b: [u8; 32] = self
            .bytes()?
            .try_into()
            .map_err(|_| "bad image id".to_owned())?;
        Ok(BlobId(b))
    }
    /// A count of following entries, bounded by what the message can hold.
    fn count(&mut self) -> Result<usize, String> {
        let n = self.u32()?;
        if n > self.buf.len() {
            return Err("bad count".into());
        }
        Ok(n)
    }
}

fn io(e: std::io::Error) -> String {
    format!("connection: {e}")
}

/// `notes and tokens`: count, then (id, token) pairs.
fn put_tokens(mut o: Out, t: &BTreeMap<String, String>) -> Out {
    o = o.u32(t.len());
    for (id, tok) in t {
        o = o.str(id).str(tok);
    }
    o
}

fn get_tokens(m: &mut In) -> Result<BTreeMap<String, String>, String> {
    let n = m.count()?;
    let mut t = BTreeMap::new();
    for _ in 0..n {
        let id = m.note()?;
        t.insert(id, m.str()?);
    }
    Ok(t)
}

fn put_blob_ids(mut o: Out, list: &[(String, BlobId)]) -> Out {
    o = o.u32(list.len());
    for (id, b) in list {
        o = o.str(id).bytes(&b.0);
    }
    o
}

fn get_blob_ids(m: &mut In) -> Result<Vec<(String, BlobId)>, String> {
    let n = m.count()?;
    (0..n).map(|_| Ok((m.note()?, m.blob_id()?))).collect()
}

/* --------------------------------------------------------------- state --- */

/// Both files' versions when two devices last finished an exchange of a note.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Seen {
    mine: String,
    theirs: String,
}

#[derive(Serialize, Deserialize, Default)]
struct PeerState {
    notes: BTreeMap<String, Seen>,
}

fn load(path: &Path) -> PeerState {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(path: &Path, state: &PeerState) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let json = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    fs::write(&tmp, json)
        .and_then(|_| fs::rename(&tmp, path))
        .map_err(|e| e.to_string())
}

fn tokens<L: Local>(local: &L) -> Result<BTreeMap<String, String>, String> {
    local
        .ids()?
        .into_iter()
        .map(|id| {
            let t = local.token(&id)?;
            Ok((id, t))
        })
        .collect()
}

/// The final versions to report to the peer: notes still missing images are left out, so
/// neither side counts them as in step and the next meeting retries the images.
fn final_tokens<L: Local>(
    local: &L,
    incomplete: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, String> {
    let mut t = tokens(local)?;
    t.retain(|id, _| !incomplete.contains(id));
    Ok(t)
}

/// Remember the notes both sides now have and are in step on.
fn remember(mine: &BTreeMap<String, String>, theirs: &BTreeMap<String, String>) -> PeerState {
    let notes = mine
        .iter()
        .filter_map(|(id, m)| {
            theirs.get(id).map(|t| {
                (
                    id.clone(),
                    Seen {
                        mine: m.clone(),
                        theirs: t.clone(),
                    },
                )
            })
        })
        .collect();
    PeerState { notes }
}

/// Apply an update from the peer: create the note if it's new here, else append only news.
fn take<L: Local>(
    local: &L,
    id: &str,
    update: Vec<u8>,
    exists: bool,
    report: &mut Report,
) -> Result<(), String> {
    if !exists {
        local.append_remote(id, &[update])?;
        report.created.push(id.to_owned());
    } else if local.is_news(id, &update)? {
        local.append_remote(id, &[update])?;
        report.changed.push(id.to_owned());
    } else {
        return Ok(());
    }
    report.records_pulled += 1;
    Ok(())
}

fn send_blob<L: Local>(local: &L, s: &mut impl Write, id: &str, b: &BlobId) -> Result<(), String> {
    match local.blob(id, b) {
        Ok(data) => Out::new(BLOB).bytes(&data).send(s),
        Err(_) => Out::new(NO_BLOB).send(s),
    }
}

/// Receive one image (or its absence); `false` if it didn't arrive.
fn recv_blob<L: Local>(local: &L, s: &mut impl Read, id: &str, b: &BlobId) -> Result<bool, String> {
    let mut m = In::recv(s)?;
    match m.tag() {
        NO_BLOB => Ok(false),
        BLOB => {
            let data = m.bytes()?;
            // Stored by content hash: a peer can't place other bytes under this ID.
            if BlobId::of(&data) != *b {
                return Err("an image arrived damaged".into());
            }
            local.put_blob(id, &data)?;
            Ok(true)
        }
        t => Err(format!("unexpected message {t} (wanted an image)")),
    }
}

/// Images that `notes` reference but this device lacks.
fn missing<L: Local>(local: &L, notes: &BTreeSet<String>) -> Result<Vec<(String, BlobId)>, String> {
    let have = local.ids()?.into_iter().collect::<BTreeSet<_>>();
    let mut out = Vec::new();
    for id in notes.iter().filter(|id| have.contains(*id)) {
        out.extend(
            local
                .missing_blobs(id)?
                .into_iter()
                .map(|b| (id.clone(), b)),
        );
    }
    Ok(out)
}

/* -------------------------------------------------------------- driver --- */

/// Sync with the peer at the other end of `s`, driving the exchange. `state_path` is this
/// device's memory of that peer.
pub fn sync_with<L: Local, S: Read + Write>(
    local: &L,
    s: &mut S,
    state_path: &Path,
) -> Result<Report, String> {
    let state = load(state_path);
    let mut report = Report::default();
    let mine = tokens(local)?;
    put_tokens(Out::new(HELLO).u32(VERSION as usize), &mine).send(s)?;
    let mut m = In::expect(s, LIST)?;
    let version = m.u32()?;
    if version != VERSION as usize {
        return Err(format!(
            "the other device runs another version of nearby sync ({version}, this one {VERSION}): update both"
        ));
    }
    let theirs = get_tokens(&mut m)?;

    // Decide, per note, what to do.
    let mut delete_there = Vec::new();
    let mut want: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    let mut give_whole = Vec::new();
    let ids: BTreeSet<&String> = mine.keys().chain(theirs.keys()).collect();
    for id in ids {
        let seen = state.notes.get(id);
        match (mine.get(id), theirs.get(id)) {
            // Deleted there since we last met, and not changed here since: delete here.
            (Some(m), None) if seen.is_some_and(|s| s.mine == *m) => {
                local.delete(id)?;
                report.deleted.push(id.clone());
            }
            // New here, or changed here since it was deleted there: give it.
            (Some(_), None) => give_whole.push(id.clone()),
            // Deleted here since we last met, and not changed there since: delete there.
            (None, Some(t)) if seen.is_some_and(|s| s.theirs == *t) => {
                delete_there.push(id.clone())
            }
            (None, Some(_)) => want.push((id.clone(), None)),
            (Some(m), Some(t)) => {
                if seen.is_none_or(|s| s.mine != *m || s.theirs != *t) {
                    want.push((id.clone(), Some(local.state_vector(id)?)));
                }
            }
            (None, None) => unreachable!(),
        }
    }

    // Their side of every note that differs.
    let mut o = Out::new(WANT).u32(delete_there.len());
    for id in &delete_there {
        o = o.str(id);
    }
    o = o.u32(want.len());
    for (id, sv) in &want {
        o = o.str(id).bytes(sv.as_deref().unwrap_or(&[]));
    }
    o.send(s)?;
    let mut m = In::expect(s, HAVE)?;
    let n = m.count()?;
    let mut their_sv = Vec::new();
    let mut touched = BTreeSet::new();
    for _ in 0..n {
        let id = m.note()?;
        let update = m.bytes()?;
        let sv = m.bytes()?;
        if !want.iter().any(|(w, _)| *w == id) {
            return Err(format!(
                "the other device sent a note that wasn't asked for ({id})"
            ));
        }
        take(local, &id, update, mine.contains_key(&id), &mut report)?;
        their_sv.push((id.clone(), sv));
        touched.insert(id);
    }

    // Our side, for the notes they had and the ones they lack.
    let mut o = Out::new(GIVE).u32(their_sv.len() + give_whole.len());
    for (id, sv) in &their_sv {
        o = o.str(id).bytes(&local.diff(id, sv)?);
    }
    for id in &give_whole {
        o = o.str(id).bytes(&local.snapshot(id)?);
        touched.insert(id.clone());
    }
    report.records_pushed += their_sv.len() + give_whole.len();
    o.send(s)?;

    // Images: theirs first, then ours.
    let mut m = In::expect(s, NEED)?;
    for (id, b) in get_blob_ids(&mut m)? {
        send_blob(local, s, &id, &b)?;
    }
    let lacking = missing(local, &touched)?;
    put_blob_ids(Out::new(WANT_BLOBS), &lacking).send(s)?;
    let mut incomplete = BTreeSet::new();
    for (id, b) in &lacking {
        if !recv_blob(local, s, id, b)? {
            incomplete.insert(id.clone());
        }
    }
    let theirs_now = get_tokens(&mut In::expect(s, DONE)?)?;
    let mine_now = final_tokens(local, &incomplete)?;
    put_tokens(Out::new(BYE), &mine_now).send(s)?;
    save(state_path, &remember(&mine_now, &theirs_now))?;
    Ok(report)
}

/* ------------------------------------------------------------- answerer --- */

/// Answer a peer that drives the exchange (see [`sync_with`]).
pub fn serve<L: Local, S: Read + Write>(
    local: &L,
    s: &mut S,
    state_path: &Path,
) -> Result<Report, String> {
    let mut report = Report::default();
    let mut m = In::expect(s, HELLO)?;
    let version = m.u32()?;
    get_tokens(&mut m)?; // the driver decides; its list is checked by parsing only
    let mine = tokens(local)?;
    put_tokens(Out::new(LIST).u32(VERSION as usize), &mine).send(s)?;
    if version != VERSION as usize {
        return Err(format!(
            "the other device runs another version of nearby sync ({version})"
        ));
    }

    let mut m = In::expect(s, WANT)?;
    for _ in 0..m.count()? {
        let id = m.note()?;
        // Only as it was when we listed it: a change since then beats the delete.
        if mine
            .get(&id)
            .is_some_and(|t| local.token(&id).ok().as_ref() == Some(t))
        {
            local.delete(&id)?;
            report.deleted.push(id);
        }
    }
    let mut have = Out::new(HAVE);
    let mut count = 0;
    let mut parts = Vec::new();
    for _ in 0..m.count()? {
        let id = m.note()?;
        let sv = m.bytes()?;
        if mine.contains_key(&id) && !report.deleted.contains(&id) {
            parts.push((local.diff(&id, &sv)?, local.state_vector(&id)?, id));
            count += 1;
        }
    }
    have = have.u32(count);
    let mut touched = BTreeSet::new();
    for (update, sv, id) in parts {
        have = have.str(&id).bytes(&update).bytes(&sv);
        touched.insert(id);
    }
    report.records_pushed += count;
    have.send(s)?;

    let mut m = In::expect(s, GIVE)?;
    let mut here: BTreeSet<String> = local.ids()?.into_iter().collect();
    for _ in 0..m.count()? {
        let id = m.note()?;
        let update = m.bytes()?;
        take(local, &id, update, here.contains(&id), &mut report)?;
        here.insert(id.clone());
        touched.insert(id);
    }

    let lacking = missing(local, &touched)?;
    put_blob_ids(Out::new(NEED), &lacking).send(s)?;
    let mut incomplete = BTreeSet::new();
    for (id, b) in &lacking {
        if !recv_blob(local, s, id, b)? {
            incomplete.insert(id.clone());
        }
    }
    let mut m = In::expect(s, WANT_BLOBS)?;
    for (id, b) in get_blob_ids(&mut m)? {
        send_blob(local, s, &id, &b)?;
    }
    let mine_now = final_tokens(local, &incomplete)?;
    put_tokens(Out::new(DONE), &mine_now).send(s)?;
    let theirs_now = get_tokens(&mut In::expect(s, BYE)?)?;
    save(state_path, &remember(&mine_now, &theirs_now))?;
    Ok(report)
}

#[cfg(test)]
mod limits_tests {
    use super::*;

    #[test]
    fn a_huge_announced_length_fails_without_waiting_or_allocating_it() {
        // Announces 100 MB, sends 3 bytes, then the connection ends.
        let mut wire: Vec<u8> = (100u32 << 20).to_le_bytes().to_vec();
        wire.extend_from_slice(b"abc");
        assert!(In::recv_max(&mut wire.as_slice(), MAX_MSG).is_err());
        // Over the limit for a stranger: refused from the header alone.
        let mut wire: Vec<u8> = (2u32 << 20).to_le_bytes().to_vec();
        wire.extend(vec![1u8; 2 << 20]);
        assert!(In::recv_max(&mut wire.as_slice(), 1 << 20).is_err());
        let mut ok: Vec<u8> = 3u32.to_le_bytes().to_vec();
        ok.extend_from_slice(&[7, 1, 2]);
        assert_eq!(In::recv_max(&mut ok.as_slice(), 1 << 20).unwrap().tag(), 7);
    }
}
