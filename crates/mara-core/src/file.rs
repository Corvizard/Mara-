//! An open note's file: appends edits, stores images, and compacts (ADR 0009).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::container::{self, BlobRef, Record};
use crate::{BlobId, Error, Note};

/// Compact on open once this many update records have piled up...
const COMPACT_UPDATES: usize = 500;
/// ...or once unreferenced image bytes exceed this share of all image bytes (percent).
const COMPACT_DEAD_PERCENT: u64 = 25;

/// The open note's file. Edits are queued with [`NoteFile::push_update`] and written by
/// [`NoteFile::flush`]; images are written at once by [`NoteFile::put_blob`].
pub struct NoteFile {
    path: PathBuf,
    blobs: HashMap<BlobId, BlobRef>,
    valid_len: u64,
    pending: Vec<Vec<u8>>,
}

impl NoteFile {
    /// Open a note file: load its document, repair a torn tail, convert a legacy file,
    /// and compact it if it has grown wasteful.
    pub fn open(path: impl Into<PathBuf>) -> Result<(Note, Self), Error> {
        let path = path.into();
        let contents = container::read(&path)?;
        let note = Note::new();
        for update in &contents.updates {
            note.apply_update(update)?;
        }
        let mut file = Self {
            path,
            blobs: contents.blobs.clone(),
            valid_len: contents.valid_len,
            pending: Vec::new(),
        };
        let wasteful = contents.updates.len() > COMPACT_UPDATES
            || file.dead_share(&note) > COMPACT_DEAD_PERCENT;
        if contents.legacy || wasteful {
            file.compact(&note)?;
        }
        Ok((note, file))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Queue an edit (a Yjs update) to be appended by the next flush.
    pub fn push_update(&mut self, update: Vec<u8>) {
        self.pending.push(update);
    }

    pub fn is_dirty(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Append queued edits to the file.
    pub fn flush(&mut self) -> Result<(), Error> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let records: Vec<Record<'_>> = self.pending.iter().map(|u| Record::Update(u)).collect();
        let (len, _) = container::append(&self.path, self.valid_len, &records)?;
        self.valid_len = len;
        self.pending.clear();
        Ok(())
    }

    /// Store image bytes (once per distinct content) and return their ID.
    pub fn put_blob(&mut self, data: &[u8]) -> Result<BlobId, Error> {
        let id = BlobId::of(data);
        if !self.blobs.contains_key(&id) {
            // Queued edits go first, so the file order matches the order they happened.
            self.flush()?;
            let (len, placed) =
                container::append(&self.path, self.valid_len, &[Record::Blob(id, data)])?;
            self.valid_len = len;
            self.blobs.extend(placed);
        }
        Ok(id)
    }

    pub fn has_blob(&self, id: &BlobId) -> bool {
        self.blobs.contains_key(id)
    }

    /// Images the document refers to that this file doesn't hold (for example, added on
    /// another device and not downloaded yet).
    pub fn missing_blobs(&self, note: &Note) -> Vec<BlobId> {
        note.referenced_blobs()
            .into_iter()
            .filter(|id| !self.blobs.contains_key(id))
            .collect()
    }

    /// Append updates that came from elsewhere (sync). Local queued edits are written
    /// first. Returns the file length before and after the remote records, so the caller
    /// can tell whether everything before them had already been sent.
    pub fn append_remote(&mut self, note: &Note, updates: &[Vec<u8>]) -> Result<(u64, u64), Error> {
        self.flush()?;
        let before = self.valid_len;
        for u in updates {
            note.apply_update(u)?;
        }
        let records: Vec<Record<'_>> = updates.iter().map(|u| Record::Update(u)).collect();
        let (after, _) = container::append(&self.path, self.valid_len, &records)?;
        self.valid_len = after;
        Ok((before, after))
    }

    /// Read an image's bytes.
    pub fn blob(&self, id: &BlobId) -> Result<Vec<u8>, Error> {
        let at = self
            .blobs
            .get(id)
            .ok_or_else(|| Error::Format(format!("no blob {}", id.to_hex())))?;
        container::read_blob(&self.path, *at)
    }

    /// Rewrite the file as one merged update plus only the images still referenced.
    /// Images are referenced by an item *after* they're stored, so store an image and add
    /// its item within one open session: reopening in between would drop the image.
    /// Undo history lives in the UI's memory only, so this is safe whenever the note is
    /// (re)opened.
    pub fn compact(&mut self, note: &Note) -> Result<(), Error> {
        let keep = note.referenced_blobs();
        let mut kept: Vec<(BlobId, Vec<u8>)> = Vec::new();
        for id in self.blobs.keys().filter(|id| keep.contains(id)) {
            kept.push((*id, self.blob(id)?));
        }
        let update = note.to_bytes();
        let mut records = vec![Record::Update(&update)];
        records.extend(kept.iter().map(|(id, data)| Record::Blob(*id, data)));
        container::write_atomic(&self.path, &records)?;
        let reread = container::read(&self.path)?;
        self.blobs = reread.blobs;
        self.valid_len = reread.valid_len;
        self.pending.clear();
        Ok(())
    }

    /// Percentage of stored image bytes that no item references.
    fn dead_share(&self, note: &Note) -> u64 {
        let keep = note.referenced_blobs();
        let total: u64 = self.blobs.values().map(|b| u64::from(b.len)).sum();
        if total == 0 {
            return 0;
        }
        let dead: u64 = self
            .blobs
            .iter()
            .filter(|(id, _)| !keep.contains(id))
            .map(|(_, b)| u64::from(b.len))
            .sum();
        dead * 100 / total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use yrs::{Map, MapPrelim, ReadTxn, Text, Transact};

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mara-file-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        let _ = fs::remove_file(&p);
        p
    }

    /// Make an edit on `note` and return it as an incremental update (like the UI sends).
    /// Root types (`get_or_insert_*`) must be fetched *before* calling this: fetching one
    /// needs its own write transaction and would deadlock inside `f`.
    fn edit(note: &Note, f: impl FnOnce(&mut yrs::TransactionMut<'_>)) -> Vec<u8> {
        let sv = note.doc().transact().state_vector();
        {
            let mut txn = note.doc().transact_mut();
            f(&mut txn);
        }
        note.doc().transact().encode_state_as_update_v1(&sv)
    }

    fn add_image(txn: &mut yrs::TransactionMut<'_>, items: &yrs::MapRef, key: &str, id: BlobId) {
        items.insert(
            txn,
            key,
            MapPrelim::from([("kind", "image".to_string()), ("blob", id.to_hex())]),
        );
    }

    #[test]
    fn edits_append_instead_of_rewriting() {
        let p = tmp("append.mara");
        Note::new().save(&p).unwrap();
        let (note, mut file) = NoteFile::open(&p).unwrap();
        let big = vec![7u8; 5 << 20]; // a 5 MB "image"
        let id = file.put_blob(&big).unwrap();
        let items = note.doc().get_or_insert_map("items");
        file.push_update(edit(&note, |t| add_image(t, &items, "img", id)));
        file.flush().unwrap();
        let before = fs::metadata(&p).unwrap().len();
        let text = note.doc().get_or_insert_text("t");
        for i in 0..100 {
            file.push_update(edit(&note, |t| text.insert(t, i, "x")));
        }
        file.flush().unwrap();
        let grown = fs::metadata(&p).unwrap().len() - before;
        assert!(
            grown < 10_000,
            "typing 100 chars grew the file by {grown} bytes"
        );
        let (reloaded, file2) = NoteFile::open(&p).unwrap();
        assert_eq!(file2.blob(&id).unwrap(), big);
        assert_eq!(reloaded.to_bytes(), note.to_bytes());
    }

    #[test]
    fn same_image_is_stored_once() {
        let p = tmp("dedupe.mara");
        Note::new().save(&p).unwrap();
        let (_, mut file) = NoteFile::open(&p).unwrap();
        let a = file.put_blob(b"same bytes").unwrap();
        let len = fs::metadata(&p).unwrap().len();
        let b = file.put_blob(b"same bytes").unwrap();
        assert_eq!(a, b);
        assert_eq!(fs::metadata(&p).unwrap().len(), len);
    }

    #[test]
    fn compaction_drops_unreferenced_images_only() {
        let p = tmp("compact.mara");
        Note::new().save(&p).unwrap();
        let (note, mut file) = NoteFile::open(&p).unwrap();
        let keep = file.put_blob(b"kept image").unwrap();
        let gone = file.put_blob(&vec![1u8; 4096]).unwrap();
        let items = note.doc().get_or_insert_map("items");
        file.push_update(edit(&note, |t| {
            add_image(t, &items, "a", keep);
            add_image(t, &items, "b", gone);
        }));
        file.push_update(edit(&note, |t| {
            items.remove(t, "b");
        }));
        file.flush().unwrap();
        let before = fs::metadata(&p).unwrap().len();
        file.compact(&note).unwrap();
        assert!(fs::metadata(&p).unwrap().len() < before);
        assert_eq!(file.blob(&keep).unwrap(), b"kept image");
        assert!(file.blob(&gone).is_err());
        let (reloaded, _) = NoteFile::open(&p).unwrap();
        assert_eq!(
            reloaded.referenced_blobs().into_iter().collect::<Vec<_>>(),
            vec![keep]
        );
    }

    #[test]
    fn legacy_file_is_converted_on_open() {
        let p = tmp("legacy.mara");
        let note = Note::new();
        let meta = note.doc().get_or_insert_map("meta");
        meta.insert(&mut note.doc().transact_mut(), "title", "Old");
        fs::write(&p, note.to_bytes()).unwrap(); // the pre-container format
        let (opened, _) = NoteFile::open(&p).unwrap();
        assert_eq!(opened.title(), "Old");
        assert_eq!(&fs::read(&p).unwrap()[..4], b"MARA");
    }
}
