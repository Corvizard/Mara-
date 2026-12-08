//! Mara core: the note format and saving/loading it to local disk.
//!
//! A note is a Yjs document ([`yrs::Doc`]) stored in an append-only container file with
//! its images (ADR 0005, ADR 0009; see [`container`]). Every build (`mara`, `mara-sync`, `mara-server`) shares this format, so
//! notes move between builds unchanged. This crate must stay free of network, auth and
//! crypto code (ADR 0007).

use std::fmt;
use std::io;
use std::path::Path;

use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, Map, ReadTxn, StateVector, Transact, Update};

pub mod container;
mod file;
mod store;
pub use container::BlobId;
pub use file::NoteFile;
pub use store::{NoteId, NoteInfo, NoteStore, folder_name};
/// The CRDT library notes are made of, for code that edits a note outside the UI.
pub use yrs;

/// A single note: one self-contained Yjs document.
#[derive(Default)]
pub struct Note {
    doc: Doc,
}

impl Note {
    /// An empty note.
    pub fn new() -> Self {
        Self::default()
    }

    /// The underlying Yjs document, for reading and editing.
    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    /// Encode the whole note as a Yjs update (the on-disk format).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default())
    }

    /// Decode a note from bytes produced by [`Note::to_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let note = Self::new();
        note.apply_update(bytes)?;
        Ok(note)
    }

    /// Apply an incremental Yjs update (for example, one edit sent by the UI).
    pub fn apply_update(&self, update: &[u8]) -> Result<(), Error> {
        let update = Update::decode_v1(update).map_err(|e| Error::Format(e.to_string()))?;
        self.doc
            .transact_mut()
            .apply_update(update)
            .map_err(|e| Error::Format(e.to_string()))
    }

    /// What this note has seen, as an encoded Yjs state vector (nearby sync, plan 0020).
    pub fn state_vector(&self) -> Vec<u8> {
        self.doc.transact().state_vector().encode_v1()
    }

    /// Everything this note has that a copy with state vector `sv` lacks, as a Yjs update.
    /// It always carries the note's whole set of deletions, so it is rarely empty: use
    /// [`Note::is_news`] on the receiving side.
    /// An empty `sv` stands for a copy that has nothing: the whole note.
    pub fn diff(&self, sv: &[u8]) -> Result<Vec<u8>, Error> {
        let sv = if sv.is_empty() {
            StateVector::default()
        } else {
            StateVector::decode_v1(sv).map_err(|e| Error::Format(e.to_string()))?
        };
        Ok(self.doc.transact().encode_state_as_update_v1(&sv))
    }

    /// Whether applying `update` would change this note: new content or new deletions.
    /// A state vector alone can't tell, as it counts insertions only.
    pub fn is_news(&self, update: &[u8]) -> Result<bool, Error> {
        let copy = Note::from_bytes(&self.to_bytes())?;
        let before = copy.doc.transact().snapshot();
        copy.apply_update(update)?;
        let after = copy.doc.transact().snapshot();
        Ok(after != before)
    }

    /// The note's title (`meta.title`), or an empty string if it has none.
    pub fn title(&self) -> String {
        let meta = self.doc.get_or_insert_map("meta");
        let txn = self.doc.transact();
        meta.get(&txn, "title")
            .map(|v| v.to_string(&txn))
            .unwrap_or_default()
    }

    /// The note's folder (`meta.folder`, ADR 0014), or an empty string for the top level.
    pub fn folder(&self) -> String {
        let meta = self.doc.get_or_insert_map("meta");
        let txn = self.doc.transact();
        meta.get(&txn, "folder")
            .map(|v| v.to_string(&txn))
            .unwrap_or_default()
    }

    /// Load a note's document from a file (read-only; image bytes are not read).
    pub fn load(path: impl AsRef<Path>) -> Result<Self, Error> {
        let contents = container::read(path.as_ref())?;
        let note = Self::new();
        for update in &contents.updates {
            note.apply_update(update)?;
        }
        Ok(note)
    }

    /// Save the document as a fresh container (no images), atomically.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        container::write_atomic(
            path.as_ref(),
            &[container::Record::Update(&self.to_bytes())],
        )
    }

    /// Blobs referenced by items (any item field named `blob` holding a blob ID in hex).
    pub fn referenced_blobs(&self) -> std::collections::HashSet<BlobId> {
        let items = self.doc.get_or_insert_map("items");
        let txn = self.doc.transact();
        items
            .iter(&txn)
            .filter_map(|(_, item)| item.cast::<yrs::MapRef>().ok())
            .filter_map(|item| item.get(&txn, "blob"))
            .filter_map(|v| BlobId::from_hex(&v.to_string(&txn)))
            .collect()
    }
}

/// Errors from loading or saving a note.
#[derive(Debug)]
pub enum Error {
    /// Reading or writing the file failed.
    Io(io::Error),
    /// The bytes are not a valid Mara note.
    Format(String),
    /// A note ID that is not one this store could have produced.
    InvalidId(String),
    /// A folder name the store won't accept (message for the user).
    InvalidFolder(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "note file I/O failed: {e}"),
            Error::Format(e) => write!(f, "not a valid note: {e}"),
            Error::InvalidId(id) => write!(f, "invalid note id: {id:?}"),
            Error::InvalidFolder(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Format(_) | Error::InvalidId(_) | Error::InvalidFolder(_) => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use yrs::{GetString, Text};

    fn sample() -> Note {
        let note = Note::new();
        let items = note.doc().get_or_insert_map("items");
        let text = note.doc().get_or_insert_text("title");
        let mut txn = note.doc().transact_mut();
        items.insert(&mut txn, "a", "hello");
        text.insert(&mut txn, 0, "My note");
        drop(txn);
        note
    }

    #[test]
    fn bytes_round_trip() {
        let note = sample();
        let loaded = Note::from_bytes(&note.to_bytes()).unwrap();
        let title = loaded.doc().get_or_insert_text("title");
        let items = loaded.doc().get_or_insert_map("items");
        let txn = loaded.doc().transact();
        assert_eq!(title.get_string(&txn), "My note");
        assert_eq!(items.get(&txn, "a").unwrap().to_string(&txn), "hello");
    }

    #[test]
    fn file_round_trip_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("mara-core-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.mara");
        let note = sample();
        note.save(&path).unwrap();
        let loaded = Note::load(&path).unwrap();
        assert_eq!(loaded.to_bytes(), note.to_bytes());
        assert!(!dir.join("note.mara.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn incremental_updates_merge() {
        let a = sample();
        let b = Note::new();
        b.apply_update(&a.to_bytes()).unwrap();
        assert_eq!(b.title(), "");
        let meta = a.doc().get_or_insert_map("meta");
        let sv = b.doc().transact().state_vector();
        meta.insert(&mut a.doc().transact_mut(), "title", "Renamed");
        let delta = a.doc().transact().encode_state_as_update_v1(&sv);
        b.apply_update(&delta).unwrap();
        assert_eq!(b.title(), "Renamed");
    }

    #[test]
    fn diffs_carry_only_news() {
        use yrs::{GetString, Text};
        let a = sample();
        let b = Note::from_bytes(&a.to_bytes()).unwrap();
        // Same content: the diff isn't empty (it carries the deletions), but it's no news.
        let d = a.diff(&b.state_vector()).unwrap();
        assert!(!b.is_news(&d).unwrap());
        // An insertion on A is news to B.
        let t = a.doc().get_or_insert_text("t");
        t.insert(&mut a.doc().transact_mut(), 0, "hello world");
        let d = a.diff(&b.state_vector()).unwrap();
        assert!(b.is_news(&d).unwrap());
        b.apply_update(&d).unwrap();
        // A deletion alone leaves A's state vector as it was, yet is news to B.
        let sv = b.state_vector();
        t.remove_range(&mut a.doc().transact_mut(), 5, 6);
        assert_eq!(a.state_vector(), sv);
        let d = a.diff(&sv).unwrap();
        assert!(b.is_news(&d).unwrap());
        b.apply_update(&d).unwrap();
        let bt = b.doc().get_or_insert_text("t");
        assert_eq!(bt.get_string(&b.doc().transact()), "hello");
        assert!(!b.is_news(&a.diff(&b.state_vector()).unwrap()).unwrap());
        assert!(a.diff(b"\xff\xff").is_err());
        let whole = a.diff(&[]).unwrap();
        assert_eq!(Note::from_bytes(&whole).unwrap().to_bytes(), a.to_bytes());
    }

    /// A note written by the JavaScript `yjs` library (the UI) must load in Rust.
    #[test]
    fn reads_yjs_fixture() {
        let note = Note::from_bytes(include_bytes!("../tests/fixtures/yjs-note.bin")).unwrap();
        assert_eq!(note.title(), "From Yjs");
        let items = note.doc().get_or_insert_map("items");
        let txn = note.doc().transact();
        let item = items
            .get(&txn, "t1")
            .unwrap()
            .cast::<yrs::MapRef>()
            .unwrap();
        let text = item
            .get(&txn, "text")
            .unwrap()
            .cast::<yrs::TextRef>()
            .unwrap();
        assert_eq!(text.get_string(&txn), "hello from js");
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(
            Note::from_bytes(&[0xff, 0x00, 0x13]),
            Err(Error::Format(_))
        ));
    }
}
