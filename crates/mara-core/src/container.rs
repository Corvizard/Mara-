//! The note file format (ADR 0009): an append-only container.
//!
//! ```text
//! "MARA" · version (u8)
//! record: kind (u8) · length (u32 LE) · body
//!   kind 1 = Yjs update            body = update bytes
//!   kind 2 = blob (image bytes)    body = SHA-256 (32 bytes) · data
//!   kind 3 = generation            body = 16 bytes, new on every full rewrite
//! ```
//!
//! The generation lets sync notice that a file was rewritten (compacted), since byte offsets
//! it remembered no longer mean anything then.
//!
//! Saving appends records; loading replays updates and only indexes blobs (their bytes are
//! read on demand). A torn final record (crash mid-append) is ignored and later truncated.
//! Files without the magic are legacy notes: one raw Yjs update.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::Error;

pub const MAGIC: &[u8; 4] = b"MARA";
pub const VERSION: u8 = 1;
const HEADER_LEN: u64 = 5;
const RECORD_HEAD: u64 = 5;
const KIND_UPDATE: u8 = 1;
const KIND_BLOB: u8 = 2;
const KIND_GENERATION: u8 = 3;
const HASH_LEN: usize = 32;

/// Largest record accepted (64 MiB): a sanity limit against corrupt lengths.
pub const MAX_RECORD: u32 = 64 << 20;

/// A blob's identity: the SHA-256 of its bytes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BlobId(pub [u8; HASH_LEN]);

impl BlobId {
    pub fn of(data: &[u8]) -> Self {
        Self(Sha256::digest(data).into())
    }

    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != HASH_LEN * 2 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut out = [0u8; HASH_LEN];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

/// Where a blob's bytes sit in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlobRef {
    pub offset: u64,
    pub len: u32,
}

/// What reading a container yields.
#[derive(Debug, Default)]
pub struct Contents {
    pub updates: Vec<Vec<u8>>,
    /// File offset where each update's record starts (parallel to `updates`).
    pub update_offsets: Vec<u64>,
    pub blobs: HashMap<BlobId, BlobRef>,
    /// Set by every full rewrite; `None` for files appended from empty.
    pub generation: Option<u128>,
    /// Length of the intact prefix; anything after it is a torn record.
    pub valid_len: u64,
    pub file_len: u64,
    /// The file is a legacy raw Yjs update, not a container.
    pub legacy: bool,
}

impl Contents {
    pub fn torn(&self) -> bool {
        self.valid_len < self.file_len
    }
}

/// Read a note file: all updates, and an index of its blobs.
pub fn read(path: &Path) -> Result<Contents, Error> {
    let file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let mut r = BufReader::new(file);

    let mut header = [0u8; HEADER_LEN as usize];
    let got = read_up_to(&mut r, &mut header)?;
    if got < MAGIC.len() || &header[..4] != MAGIC {
        // Legacy: the whole file is one Yjs update.
        let mut update = header[..got].to_vec();
        r.read_to_end(&mut update)?;
        return Ok(Contents {
            updates: vec![update],
            valid_len: file_len,
            file_len,
            legacy: true,
            ..Default::default()
        });
    }
    if got < HEADER_LEN as usize {
        return Ok(Contents {
            valid_len: 0,
            file_len,
            ..Default::default()
        });
    }
    if header[4] != VERSION {
        return Err(Error::Format(format!(
            "unsupported note version {}",
            header[4]
        )));
    }

    let mut c = Contents {
        valid_len: HEADER_LEN,
        file_len,
        ..Default::default()
    };
    let mut pos = HEADER_LEN;
    loop {
        let mut head = [0u8; RECORD_HEAD as usize];
        if read_up_to(&mut r, &mut head)? < head.len() {
            break; // clean end, or a torn record head
        }
        let kind = head[0];
        let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
        let body_start = pos + RECORD_HEAD;
        if len > MAX_RECORD || body_start + u64::from(len) > file_len {
            break; // torn (or corrupt) tail: keep what came before
        }
        match kind {
            KIND_UPDATE => {
                let mut body = vec![0u8; len as usize];
                r.read_exact(&mut body)?;
                c.updates.push(body);
                c.update_offsets.push(pos);
            }
            KIND_GENERATION if len == 16 => {
                let mut g = [0u8; 16];
                r.read_exact(&mut g)?;
                c.generation = Some(u128::from_le_bytes(g));
            }
            KIND_BLOB if len as usize >= HASH_LEN => {
                let mut hash = [0u8; HASH_LEN];
                r.read_exact(&mut hash)?;
                let data_len = len - HASH_LEN as u32;
                c.blobs.insert(
                    BlobId(hash),
                    BlobRef {
                        offset: body_start + HASH_LEN as u64,
                        len: data_len,
                    },
                );
                r.seek_relative(i64::from(data_len))?;
            }
            _ => {
                // Unknown kind from a newer version: skip it, keep going.
                r.seek_relative(i64::from(len))?;
            }
        }
        pos = body_start + u64::from(len);
        c.valid_len = pos;
    }
    Ok(c)
}

/// Read one blob's bytes.
pub fn read_blob(path: &Path, at: BlobRef) -> Result<Vec<u8>, Error> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(at.offset))?;
    let mut data = vec![0u8; at.len as usize];
    f.read_exact(&mut data)?;
    Ok(data)
}

/// A record to write.
pub enum Record<'a> {
    Update(&'a [u8]),
    Blob(BlobId, &'a [u8]),
    Generation(u128),
}

impl Record<'_> {
    fn body_len(&self) -> Result<u32, Error> {
        let len = match self {
            Record::Update(u) => u.len(),
            Record::Blob(_, data) => HASH_LEN + data.len(),
            Record::Generation(_) => 16,
        };
        u32::try_from(len)
            .ok()
            .filter(|&l| l <= MAX_RECORD)
            .ok_or_else(|| Error::Format(format!("record too large ({len} bytes)")))
    }

    fn write_to(&self, w: &mut impl Write) -> Result<(), Error> {
        let (kind, len) = match self {
            Record::Update(_) => (KIND_UPDATE, self.body_len()?),
            Record::Blob(..) => (KIND_BLOB, self.body_len()?),
            Record::Generation(_) => (KIND_GENERATION, self.body_len()?),
        };
        w.write_all(&[kind])?;
        w.write_all(&len.to_le_bytes())?;
        match self {
            Record::Update(u) => w.write_all(u)?,
            Record::Blob(id, data) => {
                w.write_all(&id.0)?;
                w.write_all(data)?;
            }
            Record::Generation(g) => w.write_all(&g.to_le_bytes())?,
        }
        Ok(())
    }
}

/// Append records to an existing container (or create one), first dropping any torn tail
/// at `valid_len`. Returns the new file length and, for each blob written, where it landed.
pub fn append(
    path: &Path,
    valid_len: u64,
    records: &[Record<'_>],
) -> Result<(u64, Vec<(BlobId, BlobRef)>), Error> {
    let mut f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let mut pos = valid_len;
    if pos < HEADER_LEN {
        f.set_len(0)?;
        f.write_all(MAGIC)?;
        f.write_all(&[VERSION])?;
        pos = HEADER_LEN;
    } else {
        f.set_len(pos)?;
        f.seek(SeekFrom::Start(pos))?;
    }
    let mut buf = Vec::new();
    let mut placed = Vec::new();
    for rec in records {
        if let Record::Blob(id, data) = rec {
            let offset = pos + buf.len() as u64 + RECORD_HEAD + HASH_LEN as u64;
            placed.push((
                *id,
                BlobRef {
                    offset,
                    len: data.len() as u32,
                },
            ));
        }
        rec.write_to(&mut buf)?;
    }
    f.write_all(&buf)?;
    f.sync_data()?;
    Ok((pos + buf.len() as u64, placed))
}

/// A new generation ID: clock plus a process-local counter (unique per rewrite; no
/// randomness needed, it only has to differ from the previous one).
fn new_generation() -> u128 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos ^ (u128::from(COUNTER.fetch_add(1, Ordering::Relaxed)) << 96)
}

/// Write a fresh container (a new generation, then the given records) atomically: a
/// sibling temp file renamed into place, so a crash never leaves a half-written note.
pub fn write_atomic(path: &Path, records: &[Record<'_>]) -> Result<(), Error> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = Path::new(&tmp);
    {
        let mut f = File::create(tmp)?;
        let mut buf = Vec::from(&MAGIC[..]);
        buf.push(VERSION);
        Record::Generation(new_generation()).write_to(&mut buf)?;
        for rec in records {
            rec.write_to(&mut buf)?;
        }
        f.write_all(&buf)?;
        f.sync_all()?;
    }
    fs::rename(tmp, path)?;
    Ok(())
}

/// Like `read_exact`, but returns how many bytes it got before EOF.
fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..])? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mara-container-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        let _ = fs::remove_file(&p);
        p
    }

    #[test]
    fn write_append_read() {
        let p = tmp("war.mara");
        let img = b"fake image bytes".to_vec();
        let id = BlobId::of(&img);
        write_atomic(&p, &[Record::Update(b"u1")]).unwrap();
        let c = read(&p).unwrap();
        let (len, placed) = append(
            &p,
            c.valid_len,
            &[Record::Blob(id, &img), Record::Update(b"u2")],
        )
        .unwrap();
        assert_eq!(len, fs::metadata(&p).unwrap().len());
        let c = read(&p).unwrap();
        assert_eq!(c.updates, vec![b"u1".to_vec(), b"u2".to_vec()]);
        assert_eq!(c.blobs[&id], placed[0].1);
        assert_eq!(read_blob(&p, c.blobs[&id]).unwrap(), img);
        assert!(!c.torn() && !c.legacy);
    }

    #[test]
    fn torn_tail_is_ignored_then_truncated() {
        let p = tmp("torn.mara");
        write_atomic(&p, &[Record::Update(b"good")]).unwrap();
        let good_len = fs::metadata(&p).unwrap().len();
        // Simulate a crash mid-append: a record head promising 100 bytes, then 3 bytes.
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(&[KIND_UPDATE, 100, 0, 0, 0, 1, 2, 3]).unwrap();
        drop(f);
        let c = read(&p).unwrap();
        assert!(c.torn());
        assert_eq!(c.valid_len, good_len);
        assert_eq!(c.updates, vec![b"good".to_vec()]);
        append(&p, c.valid_len, &[Record::Update(b"next")]).unwrap();
        let c = read(&p).unwrap();
        assert!(!c.torn());
        assert_eq!(c.updates, vec![b"good".to_vec(), b"next".to_vec()]);
    }

    #[test]
    fn rewrites_get_a_new_generation_appends_keep_it() {
        let p = tmp("gen.mara");
        write_atomic(&p, &[Record::Update(b"a")]).unwrap();
        let g1 = read(&p).unwrap().generation.unwrap();
        let c = read(&p).unwrap();
        append(&p, c.valid_len, &[Record::Update(b"b")]).unwrap();
        let c = read(&p).unwrap();
        assert_eq!(c.generation, Some(g1));
        assert_eq!(c.updates.len(), 2);
        assert!(c.update_offsets[0] < c.update_offsets[1]);
        write_atomic(&p, &[Record::Update(b"ab")]).unwrap();
        assert_ne!(read(&p).unwrap().generation, Some(g1));
    }

    #[test]
    fn legacy_raw_update_is_read() {
        let p = tmp("legacy.mara");
        fs::write(&p, b"\x01\x02raw-yjs").unwrap();
        let c = read(&p).unwrap();
        assert!(c.legacy);
        assert_eq!(c.updates, vec![b"\x01\x02raw-yjs".to_vec()]);
    }

    #[test]
    fn hex_round_trip_and_rejects() {
        let id = BlobId::of(b"x");
        assert_eq!(BlobId::from_hex(&id.to_hex()), Some(id));
        assert_eq!(BlobId::from_hex("zz"), None);
        assert_eq!(BlobId::from_hex(&"g".repeat(64)), None);
    }
}
