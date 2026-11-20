//! Mara core: the note format and saving/loading it to local disk.
//!
//! A note is a Yjs document ([`yrs::Doc`]), stored on disk as its encoded Yjs update
//! (ADR 0005). Every build (`mara`, `mara-sync`, `mara-server`) shares this format, so
//! notes move between builds unchanged. This crate must stay free of network, auth and
//! crypto code (ADR 0007).

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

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
        let update = Update::decode_v1(bytes).map_err(|e| Error::Format(e.to_string()))?;
        let note = Self::new();
        note.doc
            .transact_mut()
            .apply_update(update)
            .map_err(|e| Error::Format(e.to_string()))?;
        Ok(note)
    }

    /// Load a note from a file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, Error> {
        Self::from_bytes(&fs::read(path)?)
    }

    /// Save the note to a file. Writes a sibling temp file and renames it into place, so
    /// a crash mid-save never leaves a truncated note.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let path = path.as_ref();
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        fs::write(&tmp, self.to_bytes())?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Errors from loading or saving a note.
#[derive(Debug)]
pub enum Error {
    /// Reading or writing the file failed.
    Io(io::Error),
    /// The bytes are not a valid Mara note.
    Format(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "note file I/O failed: {e}"),
            Error::Format(e) => write!(f, "not a valid note: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Format(_) => None,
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
    use yrs::{GetString, Map, Text};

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
    fn rejects_garbage() {
        assert!(matches!(
            Note::from_bytes(&[0xff, 0x00, 0x13]),
            Err(Error::Format(_))
        ));
    }
}
