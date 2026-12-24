//! A directory of notes: one self-contained `<id>.mara` file per note.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use yrs::{Map, ReadTxn, Transact};

use crate::{Error, Note, NoteFile};

const EXT: &str = "mara";

/// A note's identifier: its file name without the extension. Only lowercase ASCII
/// letters and digits, so it can never escape the store directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NoteId(String);

impl NoteId {
    /// Validate an ID received from outside (for example, from the UI).
    pub fn parse(s: &str) -> Result<Self, Error> {
        let ok = !s.is_empty()
            && s.len() <= 32
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(Error::InvalidId(s.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A new ID from the clock plus a process-local counter: unique without a random
    /// number dependency, and sortable by creation time.
    fn generate() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self(format!("{nanos:x}{n:x}"))
    }
}

/// What the note list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteInfo {
    pub id: NoteId,
    pub title: String,
    /// `meta.folder`; empty for the top level (ADR 0014).
    pub folder: String,
    /// Last edit (local or synced), Unix milliseconds. Opening or compacting a note is not
    /// an edit.
    pub edited: u64,
}

/// The longest folder name accepted, in characters.
const FOLDER_MAX: usize = 64;

/// Check and tidy a folder name: trimmed, 1–64 characters, no `/` (kept free for nesting
/// later) and no control characters.
pub fn folder_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidFolder("a folder needs a name".into()));
    }
    if name.chars().count() > FOLDER_MAX {
        return Err(Error::InvalidFolder(format!(
            "folder names can have at most {FOLDER_MAX} characters"
        )));
    }
    if name.contains('/') || name.chars().any(char::is_control) {
        return Err(Error::InvalidFolder(
            "folder names can't contain / or control characters".into(),
        ));
    }
    Ok(name.to_owned())
}

/// The note list's cache (`index.tsv`): what `list` would otherwise have to load from every
/// note file. An entry is trusted only while the file's size and mtime still match, so
/// changes made elsewhere are picked up; deleting the file just rebuilds it. Tab-separated
/// text keeps `mara-core` free of a serialization dependency.
const INDEX: &str = "index.tsv";
const INDEX_HEADER: &str = "mara-index 1";
/// Folders that hold no note yet (one name per line). Local only: a folder reaches other
/// devices once a note is in it (ADR 0014).
const FOLDERS: &str = "folders.txt";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    size: u64,
    mtime: u128,
    edited: u64,
    folder: String,
    title: String,
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// (size, mtime in nanoseconds) of a file, the cache's validity check.
fn stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), mtime))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Write `data` to `path` atomically (temporary file, then rename).
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), Error> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// The notes directory.
pub struct NoteStore {
    dir: PathBuf,
}

impl NoteStore {
    /// Open (creating if needed) a notes directory.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, Error> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn exists(&self, id: &NoteId) -> bool {
        self.path(id).exists()
    }

    /// Make sure a note with this ID exists (an empty one if not), for notes that arrive
    /// from another device.
    pub fn ensure(&self, id: &NoteId) -> Result<(), Error> {
        if !self.exists(id) {
            Note::new().save(self.path(id))?;
        }
        Ok(())
    }

    pub fn path(&self, id: &NoteId) -> PathBuf {
        self.dir.join(format!("{}.{EXT}", id.0))
    }

    fn read_index(&self) -> HashMap<String, Entry> {
        let Ok(text) = fs::read_to_string(self.dir.join(INDEX)) else {
            return HashMap::new();
        };
        let mut lines = text.lines();
        if lines.next() != Some(INDEX_HEADER) {
            return HashMap::new(); // unknown version: rebuild
        }
        lines
            .filter_map(|line| {
                let f: Vec<&str> = line.split('\t').collect();
                let [id, size, mtime, edited, folder, title] = f[..] else {
                    return None;
                };
                Some((
                    id.to_owned(),
                    Entry {
                        size: size.parse().ok()?,
                        mtime: mtime.parse().ok()?,
                        edited: edited.parse().ok()?,
                        folder: unescape(folder),
                        title: unescape(title),
                    },
                ))
            })
            .collect()
    }

    fn write_index(&self, index: &HashMap<String, Entry>) -> Result<(), Error> {
        let mut ids: Vec<&String> = index.keys().collect();
        ids.sort();
        let mut out = format!("{INDEX_HEADER}\n");
        for id in ids {
            let e = &index[id];
            out.push_str(&format!(
                "{id}\t{}\t{}\t{}\t{}\t{}\n",
                e.size,
                e.mtime,
                e.edited,
                escape(&e.folder),
                escape(&e.title)
            ));
        }
        write_atomic(&self.dir.join(INDEX), out.as_bytes())
    }

    /// All notes, last edited first. Uses the index; only notes whose files changed since
    /// they were indexed are loaded. Unreadable files are skipped rather than failing the
    /// list.
    pub fn list(&self) -> Result<Vec<NoteInfo>, Error> {
        let old = self.read_index();
        let mut index = HashMap::with_capacity(old.len());
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some(EXT) {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| NoteId::parse(s).ok())
            else {
                continue;
            };
            let Some((size, mtime)) = stamp(&path) else {
                continue;
            };
            let cached = old.get(&id.0);
            let entry = match cached {
                Some(e) if e.size == size && e.mtime == mtime => e.clone(),
                _ => {
                    let Ok(note) = Note::load(&path) else {
                        continue;
                    };
                    Entry {
                        size,
                        mtime,
                        // Changed outside this store's knowledge: keep the known edit time
                        // (compaction is not an edit), else fall back to the file's mtime.
                        edited: cached.map_or((mtime / 1_000_000) as u64, |e| e.edited),
                        folder: note.folder(),
                        title: note.title(),
                    }
                }
            };
            index.insert(id.0, entry);
        }
        if index != old {
            // A failed cache write only costs speed next time.
            let _ = self.write_index(&index);
        }
        let mut notes: Vec<NoteInfo> = index
            .into_iter()
            .map(|(id, e)| NoteInfo {
                id: NoteId(id),
                title: e.title,
                folder: e.folder,
                edited: e.edited,
            })
            .collect();
        notes.sort_by(|a, b| {
            b.edited
                .cmp(&a.edited)
                .then_with(|| (b.id.0.len(), &b.id.0).cmp(&(a.id.0.len(), &a.id.0)))
        });
        Ok(notes)
    }

    /// Record that `note` (the note with this ID, as it is now) was just edited and saved:
    /// the index takes its title and folder without reloading the file.
    pub fn mark_edited(&self, id: &NoteId, note: &Note) -> Result<(), Error> {
        let Some((size, mtime)) = stamp(&self.path(id)) else {
            return Ok(()); // deleted meanwhile
        };
        let mut index = self.read_index();
        index.insert(
            id.0.clone(),
            Entry {
                size,
                mtime,
                edited: now_ms(),
                folder: note.folder(),
                title: note.title(),
            },
        );
        self.write_index(&index)
    }

    /// Move a note that is *not* open in the app to `folder` ("" = top level). The open
    /// note is moved through the UI's document instead, like its title.
    pub fn set_folder(&self, id: &NoteId, folder: &str) -> Result<(), Error> {
        let folder = if folder.is_empty() {
            String::new()
        } else {
            folder_name(folder)?
        };
        let (note, mut file) = self.open_file(id)?;
        if note.folder() == folder {
            return Ok(());
        }
        let doc = note.doc();
        let meta = doc.get_or_insert_map("meta");
        let before = doc.transact().state_vector();
        {
            let mut txn = doc.transact_mut();
            if folder.is_empty() {
                meta.remove(&mut txn, "folder");
            } else {
                meta.insert(&mut txn, "folder", folder);
            }
        }
        file.push_update(doc.transact().encode_diff_v1(&before));
        file.flush()?;
        self.mark_edited(id, &note)
    }

    /// Every folder: those holding notes plus empty ones, sorted by name (case-insensitive).
    pub fn folders(&self) -> Result<Vec<String>, Error> {
        let mut names: Vec<String> = self.empty_folders();
        for n in self.list()? {
            if !n.folder.is_empty() {
                names.push(n.folder);
            }
        }
        names.sort_by_key(|n| (n.to_lowercase(), n.clone()));
        names.dedup();
        Ok(names)
    }

    fn empty_folders(&self) -> Vec<String> {
        fs::read_to_string(self.dir.join(FOLDERS))
            .map(|t| {
                t.lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn write_empty_folders(&self, names: &[String]) -> Result<(), Error> {
        let mut text = names.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        write_atomic(&self.dir.join(FOLDERS), text.as_bytes())
    }

    /// Add a folder (it may stay empty). Returns the tidied name.
    pub fn add_folder(&self, name: &str) -> Result<String, Error> {
        let name = folder_name(name)?;
        let mut names = self.empty_folders();
        if !names.contains(&name) {
            names.push(name.clone());
            self.write_empty_folders(&names)?;
        }
        Ok(name)
    }

    /// Forget an empty folder's name. Notes are moved out by the caller, which knows
    /// which note is open.
    pub fn forget_folder(&self, name: &str) -> Result<(), Error> {
        let mut names = self.empty_folders();
        let before = names.len();
        names.retain(|n| n != name);
        if names.len() != before {
            self.write_empty_folders(&names)?;
        }
        Ok(())
    }

    /// Create and save a new note with the given title, at the top level.
    pub fn create(&self, title: &str) -> Result<(NoteId, Note), Error> {
        self.create_in(title, "")
    }

    /// Create and save a new note with the given title, in `folder` ("" = top level).
    pub fn create_in(&self, title: &str, folder: &str) -> Result<(NoteId, Note), Error> {
        let folder = if folder.is_empty() {
            String::new()
        } else {
            folder_name(folder)?
        };
        let id = NoteId::generate();
        let note = Note::new();
        let meta = note.doc().get_or_insert_map("meta");
        {
            let mut txn = note.doc().transact_mut();
            meta.insert(&mut txn, "title", title);
            if !folder.is_empty() {
                meta.insert(&mut txn, "folder", folder);
            }
        }
        note.save(self.path(&id))?;
        self.mark_edited(&id, &note)?;
        Ok((id, note))
    }

    /// Copy a note, media included, under a new ID and `title`, in the same folder. The
    /// source must be saved: this copies its file.
    pub fn duplicate(&self, id: &NoteId, title: &str) -> Result<NoteId, Error> {
        let copy = NoteId::generate();
        write_atomic(&self.path(&copy), &fs::read(self.path(id))?)?;
        let (note, mut file) = self.open_file(&copy)?;
        let doc = note.doc();
        let meta = doc.get_or_insert_map("meta");
        let before = doc.transact().state_vector();
        meta.insert(&mut doc.transact_mut(), "title", title);
        file.push_update(doc.transact().encode_diff_v1(&before));
        file.flush()?;
        self.mark_edited(&copy, &note)?;
        Ok(copy)
    }

    /// Open a note for editing: its document plus its file handle (ADR 0009).
    pub fn open_file(&self, id: &NoteId) -> Result<(Note, NoteFile), Error> {
        NoteFile::open(self.path(id))
    }

    pub fn load(&self, id: &NoteId) -> Result<Note, Error> {
        Note::load(self.path(id))
    }

    pub fn delete(&self, id: &NoteId) -> Result<(), Error> {
        fs::remove_file(self.path(id))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> NoteStore {
        let dir = std::env::temp_dir().join(format!("mara-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        NoteStore::open(dir).unwrap()
    }

    #[test]
    fn duplicate_is_independent_and_keeps_folder_and_media() {
        let store = temp_store("duplicate");
        let (a, _) = store.create_in("Trip", "Work").unwrap();
        let blob = {
            let (note, mut file) = store.open_file(&a).unwrap();
            let blob = file.put_blob(b"picture").unwrap();
            let items = note.doc().get_or_insert_map("items");
            let before = note.doc().transact().state_vector();
            let item = yrs::MapPrelim::from([("blob", blob.to_hex())]);
            items.insert(&mut note.doc().transact_mut(), "x", item);
            file.push_update(note.doc().transact().encode_diff_v1(&before));
            file.flush().unwrap();
            blob
        };
        let b = store.duplicate(&a, "Trip copy").unwrap();
        assert_ne!(a, b);
        let list = store.list().unwrap();
        assert_eq!(list[0].id, b, "the copy is the latest edit");
        assert_eq!(
            (list[0].title.as_str(), list[0].folder.as_str()),
            ("Trip copy", "Work")
        );
        assert_eq!(list[1].title, "Trip", "the original is untouched");
        store.delete(&a).unwrap();
        let (_, file) = store.open_file(&b).unwrap();
        assert_eq!(file.blob(&blob).unwrap(), b"picture");
    }

    #[test]
    fn create_list_load_delete() {
        let store = temp_store("cycle");
        let (a, _) = store.create("First").unwrap();
        let (b, _) = store.create("Second").unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, b, "newest first");
        assert_eq!(list[1].title, "First");
        assert_eq!(store.load(&a).unwrap().title(), "First");
        store.delete(&a).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn rejects_path_tricks() {
        for bad in ["", "../x", "a/b", "A", "x.mara", &"a".repeat(33)] {
            assert!(NoteId::parse(bad).is_err(), "{bad:?} should be rejected");
        }
        assert!(NoteId::parse("abc123").is_ok());
    }

    #[test]
    fn list_skips_foreign_and_corrupt_files() {
        let store = temp_store("skip");
        store.create("Real").unwrap();
        fs::write(store.dir().join("notes.txt"), "hi").unwrap();
        fs::write(store.dir().join("bad.mara"), [0xff, 0x13]).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Real");
        fs::remove_dir_all(store.dir()).unwrap();
    }

    fn set_title(store: &NoteStore, id: &NoteId, title: &str) {
        let note = store.load(id).unwrap();
        let meta = note.doc().get_or_insert_map("meta");
        meta.insert(&mut note.doc().transact_mut(), "title", title);
        note.save(store.path(id)).unwrap();
    }

    #[test]
    fn list_uses_the_index_until_a_file_changes() {
        let store = temp_store("index");
        let (id, _) = store.create("Real title").unwrap();
        assert_eq!(store.list().unwrap()[0].title, "Real title");
        // Doctor the cached title: a list that doesn't reload the file shows it.
        let idx = store.dir().join(INDEX);
        let text = fs::read_to_string(&idx)
            .unwrap()
            .replace("Real title", "Cached");
        fs::write(&idx, text).unwrap();
        assert_eq!(store.list().unwrap()[0].title, "Cached", "index entry used");
        // A change from outside (another device, another app) invalidates the entry.
        std::thread::sleep(std::time::Duration::from_millis(20));
        set_title(&store, &id, "Changed elsewhere");
        assert_eq!(store.list().unwrap()[0].title, "Changed elsewhere");
        // A deleted index is rebuilt.
        fs::remove_file(&idx).unwrap();
        assert_eq!(store.list().unwrap()[0].title, "Changed elsewhere");
        assert!(idx.exists());
        fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn sorted_by_last_edit_and_rewrites_are_not_edits() {
        let store = temp_store("sort");
        let (a, note_a) = store.create("A").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let (b, _) = store.create("B").unwrap();
        assert_eq!(store.list().unwrap()[0].id, b, "newest edit first");
        std::thread::sleep(std::time::Duration::from_millis(5));
        store.mark_edited(&a, &note_a).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list[0].id, a, "an edit moves a note to the top");
        let edited_a = list[0].edited;
        // Rewriting the file without an edit (as compaction does) keeps the edit time.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let (note, mut file) = store.open_file(&a).unwrap();
        file.compact(&note).unwrap();
        assert_eq!(store.list().unwrap()[0].edited, edited_a);
        fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn folders_live_in_notes_plus_local_empty_ones() {
        let store = temp_store("folders");
        let (a, _) = store.create("A").unwrap();
        let (b, _) = store.create_in("B", " Work ").unwrap();
        assert_eq!(store.load(&b).unwrap().folder(), "Work", "name is trimmed");
        store.set_folder(&a, "home").unwrap();
        assert_eq!(store.load(&a).unwrap().folder(), "home");
        assert_eq!(store.add_folder("Empty").unwrap(), "Empty");
        assert_eq!(store.folders().unwrap(), ["Empty", "home", "Work"]);
        let list = store.list().unwrap();
        assert_eq!(list.iter().find(|n| n.id == a).unwrap().folder, "home");
        // Back to the top level.
        store.set_folder(&a, "").unwrap();
        assert_eq!(store.load(&a).unwrap().folder(), "");
        store.forget_folder("Empty").unwrap();
        assert_eq!(store.folders().unwrap(), ["Work"]);
        for bad in ["", "  ", "a/b", "tab\there", &"x".repeat(65)] {
            assert!(folder_name(bad).is_err(), "{bad:?} should be rejected");
        }
        fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn index_survives_awkward_titles() {
        let store = temp_store("escape");
        store.create("tab\there\nnewline\\ and backslash").unwrap();
        store.list().unwrap();
        let again = store.list().unwrap(); // from the index this time
        assert_eq!(again[0].title, "tab\there\nnewline\\ and backslash");
        fs::remove_dir_all(store.dir()).unwrap();
    }

    /// Timing check (plan 0010): `cargo test -p mara-core --release -- --ignored --nocapture bench_list`.
    /// 2026-11-28: 44 ms per list before the index, 0.36 ms with it.
    #[test]
    #[ignore]
    fn bench_list() {
        use yrs::Text;
        let store = temp_store("bench");
        for n in 0..200 {
            let (id, _) = store.create(&format!("Note {n}")).unwrap();
            let (note, mut file) = store.open_file(&id).unwrap();
            let text = note.doc().get_or_insert_text("t");
            for i in 0..300 {
                let sv = note.doc().transact().state_vector();
                text.push(&mut note.doc().transact_mut(), &format!("word{i} "));
                let diff = note.doc().transact().encode_diff_v1(&sv);
                file.push_update(diff);
            }
            file.flush().unwrap();
        }
        let _ = store.list().unwrap(); // warm the page cache and build the index
        let t = std::time::Instant::now();
        for _ in 0..5 {
            assert_eq!(store.list().unwrap().len(), 200);
        }
        eprintln!("list of 200 notes: {:?} per call", t.elapsed() / 5);
        fs::remove_dir_all(store.dir()).unwrap();
    }
}
