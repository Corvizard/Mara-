//! A directory of notes: one self-contained `<id>.mara` file per note.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use yrs::{Map, Transact};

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

    /// All notes, newest first. Unreadable files are skipped rather than failing the list.
    pub fn list(&self) -> Result<Vec<NoteInfo>, Error> {
        let mut notes = Vec::new();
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
            if let Ok(note) = Note::load(&path) {
                notes.push(NoteInfo {
                    id,
                    title: note.title(),
                });
            }
        }
        notes.sort_by(|a, b| {
            (b.id.0.len(), &b.id.0).cmp(&(a.id.0.len(), &a.id.0)) // newest first
        });
        Ok(notes)
    }

    /// Create and save a new note with the given title.
    pub fn create(&self, title: &str) -> Result<(NoteId, Note), Error> {
        let id = NoteId::generate();
        let note = Note::new();
        let meta = note.doc().get_or_insert_map("meta");
        meta.insert(&mut note.doc().transact_mut(), "title", title);
        note.save(self.path(&id))?;
        Ok((id, note))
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
}
