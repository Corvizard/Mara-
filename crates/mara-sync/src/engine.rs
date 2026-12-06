//! The sync engine (plan 0005): one pass pulls new remote records into local notes, then
//! pushes local records (and images) the server lacks. Yjs merges on every device, so the
//! order records arrive in never matters.
//!
//! Local notes are reached through [`Local`], so the app can route the open note through
//! its own state (it owns that note's file while it's open) and everything else to disk.
//!
//! The server sees notes through a [`Codec`]: as they are (plain accounts), or under opaque
//! IDs with encrypted records and images (plan 0006). The engine works in server IDs and
//! learns which local note an unknown server note is from its first record.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use mara_core::container;
use mara_core::{BlobId, NoteFile, NoteId, NoteStore};
use serde::{Deserialize, Serialize};

use crate::client::{self, Client, RemoteNote};
use crate::codec::Codec;

/// A note's local records from some byte offset on.
pub struct Delta {
    pub updates: Vec<Vec<u8>>,
    pub blobs: Vec<BlobId>,
    /// File length these were read up to.
    pub len: u64,
    pub generation: Option<u128>,
}

/// After appending remote records: the file length before and after them.
pub struct Appended {
    pub before: u64,
    pub after: u64,
    pub generation: Option<u128>,
}

/// Access to this device's notes.
pub trait Local {
    fn ids(&self) -> Result<Vec<String>, String>;
    fn read_delta(&self, id: &str, from: u64) -> Result<Delta, String>;
    /// Append remote records, creating the note if it doesn't exist.
    fn append_remote(&self, id: &str, updates: &[Vec<u8>]) -> Result<Appended, String>;
    fn missing_blobs(&self, id: &str) -> Result<Vec<BlobId>, String>;
    /// Images the note's items use.
    fn used_blobs(&self, id: &str) -> Result<Vec<BlobId>, String> {
        Ok(note_of(&self.snapshot(id)?)?
            .referenced_blobs()
            .into_iter()
            .collect())
    }
    fn blob(&self, id: &str, blob: &BlobId) -> Result<Vec<u8>, String>;
    fn put_blob(&self, id: &str, data: &[u8]) -> Result<BlobId, String>;
    fn delete(&self, id: &str) -> Result<(), String>;
    /// The note's full state as one Yjs update (for server compaction).
    fn snapshot(&self, id: &str) -> Result<Vec<u8>, String>;
    /// Changes whenever the note's file does (nearby sync, plan 0020: a note is exchanged
    /// only when either side's file changed since they last met).
    fn token(&self, id: &str) -> Result<String, String>;

    /// The note's Yjs state vector (nearby sync).
    fn state_vector(&self, id: &str) -> Result<Vec<u8>, String> {
        Ok(note_of(&self.snapshot(id)?)?.state_vector())
    }
    /// What a copy with state vector `sv` lacks, as one update (nearby sync).
    fn diff(&self, id: &str, sv: &[u8]) -> Result<Vec<u8>, String> {
        note_of(&self.snapshot(id)?)?
            .diff(sv)
            .map_err(|e| e.to_string())
    }
    /// Whether `update` would change the note (nearby sync: don't append no-ops).
    fn is_news(&self, id: &str, update: &[u8]) -> Result<bool, String> {
        note_of(&self.snapshot(id)?)?
            .is_news(update)
            .map_err(|e| e.to_string())
    }
}

fn note_of(bytes: &[u8]) -> Result<mara_core::Note, String> {
    mara_core::Note::from_bytes(bytes).map_err(|e| e.to_string())
}

/// [`Local`] straight on a notes directory. The app uses this for every note that isn't
/// open; tests use it for whole devices.
pub struct DirLocal {
    pub store: NoteStore,
}

fn note_id(id: &str) -> Result<NoteId, String> {
    NoteId::parse(id).map_err(|e| e.to_string())
}

impl DirLocal {
    fn open(&self, id: &str) -> Result<(mara_core::Note, NoteFile), String> {
        let id = note_id(id)?;
        self.store.ensure(&id).map_err(|e| e.to_string())?;
        self.store.open_file(&id).map_err(|e| e.to_string())
    }
}

/// Read a note file's records from `from` on. Shared by every [`Local`].
pub fn read_delta_at(path: &Path, from: u64) -> Result<Delta, String> {
    let c = container::read(path).map_err(|e| e.to_string())?;
    let updates = c
        .updates
        .into_iter()
        .zip(c.update_offsets)
        .filter(|(_, at)| *at >= from)
        .map(|(u, _)| u)
        .collect();
    // A blob record starts 5 (head) + 32 (hash) bytes before its data.
    let blobs = c
        .blobs
        .iter()
        .filter(|(_, r)| r.offset - 37 >= from)
        .map(|(id, _)| *id)
        .collect();
    Ok(Delta {
        updates,
        blobs,
        len: c.valid_len,
        generation: c.generation,
    })
}

impl Local for DirLocal {
    fn ids(&self) -> Result<Vec<String>, String> {
        Ok(self
            .store
            .list()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|n| n.id.as_str().to_owned())
            .collect())
    }

    fn read_delta(&self, id: &str, from: u64) -> Result<Delta, String> {
        read_delta_at(&self.store.path(&note_id(id)?), from)
    }

    fn append_remote(&self, id: &str, updates: &[Vec<u8>]) -> Result<Appended, String> {
        let (note, mut file) = self.open(id)?;
        let (before, after) = file
            .append_remote(&note, updates)
            .map_err(|e| e.to_string())?;
        if after > before {
            // A synced edit is an edit: the note list sorts by it (ADR 0014).
            let _ = self.store.mark_edited(&note_id(id)?, &note);
        }
        let generation = container::read(file.path())
            .map_err(|e| e.to_string())?
            .generation;
        Ok(Appended {
            before,
            after,
            generation,
        })
    }

    fn missing_blobs(&self, id: &str) -> Result<Vec<BlobId>, String> {
        let (note, file) = self.open(id)?;
        Ok(file.missing_blobs(&note))
    }

    fn blob(&self, id: &str, blob: &BlobId) -> Result<Vec<u8>, String> {
        self.open(id)?.1.blob(blob).map_err(|e| e.to_string())
    }

    fn put_blob(&self, id: &str, data: &[u8]) -> Result<BlobId, String> {
        self.open(id)?.1.put_blob(data).map_err(|e| e.to_string())
    }

    fn delete(&self, id: &str) -> Result<(), String> {
        self.store.delete(&note_id(id)?).map_err(|e| e.to_string())
    }

    fn snapshot(&self, id: &str) -> Result<Vec<u8>, String> {
        Ok(self.open(id)?.0.to_bytes())
    }

    fn token(&self, id: &str) -> Result<String, String> {
        let m = fs::metadata(self.store.path(&note_id(id)?)).map_err(|e| e.to_string())?;
        let at = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        Ok(format!("{}:{at}", m.len()))
    }
}

/// What this device knows about each synced note. Saved as JSON next to the notes.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct NoteState {
    /// Local file bytes already sent (meaningful only within `generation`).
    pushed_len: u64,
    /// Generation of the local file `pushed_len` refers to (hex; JSON has no u128).
    generation: Option<String>,
    /// Server records already pulled (or known to be ours).
    pulled: usize,
}

#[derive(Serialize, Deserialize, Default)]
struct SyncState {
    notes: BTreeMap<String, NoteState>,
    /// When images in use were last reported to the server (Unix seconds).
    #[serde(default)]
    blobs_reported: u64,
}

/// How often a device reports the images its notes use (plan 0021 step 3c).
pub const REPORT_BLOBS_EVERY: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What one pass did.
#[derive(Debug, Default)]
pub struct Report {
    /// Notes that received remote records (the UI may need to refresh them).
    pub changed: Vec<String>,
    /// Notes that arrived from the server and didn't exist here before.
    pub created: Vec<String>,
    /// Notes deleted here because they were deleted on another device.
    pub deleted: Vec<String>,
    pub records_pushed: usize,
    pub records_pulled: usize,
    /// Notes whose server log this pass replaced with a snapshot.
    pub compacted: usize,
}

/// A note's server log is compacted once it holds this many records (plan 0008).
pub const COMPACT_AT: usize = 200;

#[derive(Debug)]
pub enum Error {
    Server(client::Error),
    Local(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Server(e) => e.fmt(f),
            Error::Local(e) => write!(f, "local notes: {e}"),
        }
    }
}

impl From<client::Error> for Error {
    fn from(e: client::Error) -> Self {
        Error::Server(e)
    }
}

impl From<String> for Error {
    fn from(e: String) -> Self {
        Error::Local(e)
    }
}

fn gen_hex(g: Option<u128>) -> Option<String> {
    g.map(|g| format!("{g:032x}"))
}

pub struct Engine<L: Local> {
    pub client: Client,
    pub local: L,
    codec: Codec,
    state_path: PathBuf,
    state: SyncState,
    /// Records a server log may hold before this device compacts it.
    pub compact_at: usize,
    /// How often images in use are reported ([`REPORT_BLOBS_EVERY`]).
    pub report_blobs_every: std::time::Duration,
}

impl<L: Local> Engine<L> {
    /// `state_path` remembers what was synced (per server account).
    pub fn new(client: Client, local: L, state_path: impl Into<PathBuf>, codec: Codec) -> Self {
        let state_path = state_path.into();
        let state = fs::read(&state_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            client,
            local,
            codec,
            state_path,
            state,
            compact_at: COMPACT_AT,
            report_blobs_every: REPORT_BLOBS_EVERY,
        }
    }

    pub fn is_encrypted(&self) -> bool {
        self.codec.is_encrypted()
    }

    fn save_state(&self) -> Result<(), String> {
        if let Some(dir) = self.state_path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = self.state_path.with_extension("tmp");
        let json = serde_json::to_vec_pretty(&self.state).map_err(|e| e.to_string())?;
        fs::write(&tmp, json)
            .and_then(|_| fs::rename(&tmp, &self.state_path))
            .map_err(|e| e.to_string())
    }

    /// Local records not yet sent. A different generation means the file was rewritten
    /// (compacted) since, so everything is sent again; the server ignores what it has.
    fn unpushed(&self, id: &str, ns: &NoteState) -> Result<Delta, String> {
        let d = self.local.read_delta(id, ns.pushed_len)?;
        if gen_hex(d.generation) == ns.generation {
            Ok(d)
        } else {
            self.local.read_delta(id, 0)
        }
    }

    /// One full pass over all notes.
    pub fn sync_once(&mut self) -> Result<Report, Error> {
        let mut report = Report::default();
        let mut remote: HashMap<String, RemoteNote> = self
            .client
            .list()?
            .into_iter()
            .map(|n| (n.id.clone(), n))
            .collect();
        let local: BTreeSet<String> = self.local.ids()?.into_iter().collect();
        // Server ID -> local ID, for every note this device knows.
        let mut s2l: HashMap<String, String> = local
            .iter()
            .chain(self.state.notes.keys())
            .map(|l| (self.codec.server_note_id(l), l.clone()))
            .collect();

        // Deleted here (known before, gone now): delete on the server too.
        let gone: Vec<String> = self
            .state
            .notes
            .keys()
            .filter(|id| !local.contains(*id))
            .cloned()
            .collect();
        for id in gone {
            let sid = self.codec.server_note_id(&id);
            if let Some(r) = remote.get_mut(&sid).filter(|r| !r.deleted) {
                self.client.delete(&sid)?;
                // The list above predates this delete: don't pull the note right back.
                r.deleted = true;
            }
            self.state.notes.remove(&id);
            self.save_state()?;
        }

        // Deleted elsewhere: delete here, unless this device edited it since (then the
        // push below brings it back: an edit wins over an older delete).
        for (sid, r) in &remote {
            let Some(id) = s2l.get(sid).filter(|id| r.deleted && local.contains(*id)) else {
                continue;
            };
            let Some(ns) = self.state.notes.get(id).cloned() else {
                continue;
            };
            if self.unpushed(id, &ns)?.updates.is_empty() {
                self.local.delete(id)?;
                self.state.notes.remove(id);
                self.save_state()?;
                report.deleted.push(id.clone());
            }
        }

        let local: BTreeSet<String> = self.local.ids()?.into_iter().collect();
        let mut sids: BTreeSet<String> =
            local.iter().map(|l| self.codec.server_note_id(l)).collect();
        sids.extend(remote.values().filter(|r| !r.deleted).map(|r| r.id.clone()));

        for sid in sids {
            let mut id = s2l.get(&sid).cloned();
            let had_local = id.as_ref().is_some_and(|l| local.contains(l));
            let mut ns = id
                .as_ref()
                .and_then(|l| self.state.notes.get(l))
                .cloned()
                .unwrap_or_default();

            let mut server_count = remote.get(&sid).map_or(0, |r| r.count);
            let server_first = remote.get(&sid).map_or(0, |r| r.first);
            // The server holds fewer records than this device pulled: it freed them (the
            // note was deleted elsewhere and this device kept editing it) or lost them (a
            // restored backup). Start over, so the push below sends the whole note.
            if server_count < ns.pulled {
                ns = NoteState::default();
            }

            // Pull.
            if server_count > ns.pulled {
                loop {
                    let (first, recs) = self.client.pull(&sid, ns.pulled)?;
                    if recs.is_empty() {
                        break;
                    }
                    let mut updates = Vec::with_capacity(recs.len());
                    for rec in &recs {
                        let (rec_id, update) =
                            self.codec.open_record(&sid, rec).map_err(Error::Local)?;
                        match &id {
                            Some(known) if *known != rec_id => {
                                return Err(Error::Local(format!(
                                    "server note {sid} mixes two notes"
                                )));
                            }
                            Some(_) => {}
                            None => {
                                NoteId::parse(&rec_id).map_err(|e| Error::Local(e.to_string()))?;
                                s2l.insert(sid.clone(), rec_id.clone());
                                id = Some(rec_id);
                            }
                        }
                        updates.push(update);
                    }
                    let note = id.as_deref().expect("set by the first record");
                    let a = self.local.append_remote(note, &updates)?;
                    // Everything before these was already sent: don't send them back. A note
                    // that only now arrived has nothing of its own to send either.
                    let fresh = !had_local && ns.pulled == 0;
                    if fresh
                        || (a.before == ns.pushed_len && gen_hex(a.generation) == ns.generation)
                    {
                        ns.pushed_len = a.after;
                        ns.generation = gen_hex(a.generation);
                    }
                    ns.pulled = first + recs.len();
                    report.records_pulled += recs.len();
                }
                if let Some(note) = &id {
                    if had_local {
                        report.changed.push(note.clone());
                    } else {
                        report.created.push(note.clone());
                    }
                    for blob in self.local.missing_blobs(note)? {
                        let body = self.client.get_blob(&self.codec.server_blob_id(&blob.0))?;
                        let data = self.codec.open_blob(&blob.0, &body).map_err(Error::Local)?;
                        if self.local.put_blob(note, &data)? != blob {
                            return Err(Error::Local(format!(
                                "image {} arrived damaged",
                                blob.to_hex()
                            )));
                        }
                    }
                }
            }
            let Some(id) = id else { continue };

            // Push: images first, so a device that pulls the records can fetch them.
            let delta = self.unpushed(&id, &ns)?;
            for blob in &delta.blobs {
                let bid = self.codec.server_blob_id(&blob.0);
                if !self.client.has_blob(&bid)? {
                    let body = self
                        .codec
                        .seal_blob(&blob.0, &self.local.blob(&id, blob)?)
                        .map_err(Error::Local)?;
                    self.client.put_blob(&bid, &body)?;
                }
            }
            if !delta.updates.is_empty() {
                let sealed = delta
                    .updates
                    .iter()
                    .map(|u| self.codec.seal_record(&id, u))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(Error::Local)?;
                let (count, accepted) = self.client.push(&sid, &sealed)?;
                // If the server's count grew by exactly what we added, nobody else pushed
                // in between, so we can skip pulling our own records back.
                if count == ns.pulled + accepted {
                    ns.pulled = count;
                }
                server_count = count;
                report.records_pushed += accepted;
            }
            ns.pushed_len = delta.len;
            ns.generation = gen_hex(delta.generation);

            // Compact the server's log: every record it holds is in this device's state
            // (pulled, or pushed by us), so the full state can replace them.
            if ns.pulled == server_count
                && server_count >= server_first.saturating_add(self.compact_at)
            {
                let state = self.local.snapshot(&id)?;
                let rec = self.codec.seal_record(&id, &state).map_err(Error::Local)?;
                if rec.len() <= crate::proto::MAX_RECORD
                    && self.client.snapshot(&sid, server_count, &rec)?
                {
                    report.compacted += 1;
                }
            }
            self.state.notes.insert(id, ns);
            self.save_state()?;
        }
        self.report_blobs()?;
        Ok(report)
    }

    /// After a complete pass, at most every [`Engine::report_blobs_every`]: tell the server
    /// which images this device's notes use, so it can delete the rest, and send any it
    /// lacks (plan 0021 step 3c). Every note was just synced, so the list is complete.
    fn report_blobs(&mut self) -> Result<(), Error> {
        let now = unix_now();
        if now
            < self
                .state
                .blobs_reported
                .saturating_add(self.report_blobs_every.as_secs())
        {
            return Ok(());
        }
        // Server ID -> (note, image), for sending missing ones.
        let mut used: HashMap<String, (String, BlobId)> = HashMap::new();
        for id in self.local.ids()? {
            for blob in self.local.used_blobs(&id)? {
                used.entry(self.codec.server_blob_id(&blob.0))
                    .or_insert((id.clone(), blob));
            }
        }
        let ids: Vec<String> = used.keys().cloned().collect();
        if let Some(missing) = self.client.blobs_in_use(&ids)? {
            for bid in missing {
                let Some((note, blob)) = used.get(&bid) else {
                    continue;
                };
                // Not on this device either: nothing to send (another device has it).
                let Ok(data) = self.local.blob(note, blob) else {
                    continue;
                };
                let body = self.codec.seal_blob(&blob.0, &data).map_err(Error::Local)?;
                self.client.put_blob(&bid, &body)?;
            }
        }
        self.state.blobs_reported = now;
        self.save_state()?;
        Ok(())
    }
}
