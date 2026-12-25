//! Note commands for the UI, plus autosave.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mara_core::{BlobId, Note, NoteFile, NoteId, NoteStore};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request, Response};

/// Save once editing has paused this long.
const SAVE_DELAY: Duration = Duration::from_millis(500);

struct Open {
    id: NoteId,
    note: Note,
    file: NoteFile,
    /// Time of the first unsaved edit, if any.
    dirty_since: Option<Instant>,
    last_edit: Instant,
}

struct Inner {
    store: NoteStore,
    open: Option<Open>,
}

impl Inner {
    fn flush(&mut self) -> Result<(), String> {
        let Inner { store, open } = self;
        if let Some(open) = open.as_mut().filter(|o| o.dirty_since.is_some()) {
            open.file.flush().map_err(err)?;
            open.dirty_since = None;
            // The note list sorts by this; a failed index write only costs speed.
            let _ = store.mark_edited(&open.id, &open.note);
        }
        Ok(())
    }

    fn open_id(&self) -> Option<&NoteId> {
        self.open.as_ref().map(|o| &o.id)
    }

    /// Move every note in `from` that isn't open to `to` ("" = top level). The open note
    /// is moved by the UI through its live document (ADR 0014).
    fn move_folder_notes(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.flush()?;
        let open = self.open_id().cloned();
        for n in self.store.list().map_err(err)? {
            if n.folder == from && Some(&n.id) != open.as_ref() {
                self.store.set_folder(&n.id, to).map_err(err)?;
            }
        }
        Ok(())
    }
}

/// Shared app state: the notes directory and the currently open note.
#[derive(Clone)]
pub struct State(Arc<Mutex<Inner>>);

impl State {
    pub fn open(dir: PathBuf) -> Result<Self, mara_core::Error> {
        let store = NoteStore::open(dir)?;
        Ok(Self(Arc::new(Mutex::new(Inner { store, open: None }))))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock must not lose the user's note: keep going.
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Run `f` on the note if it's the open one. Sync uses this: while a note is open,
    /// its file belongs to the app.
    #[cfg(feature = "sync")]
    pub fn with_open<T>(&self, id: &str, f: impl FnOnce(&Note, &mut NoteFile) -> T) -> Option<T> {
        let mut inner = self.lock();
        let open = inner.open.as_mut().filter(|o| o.id.as_str() == id)?;
        Some(f(&open.note, &mut open.file))
    }

    /// Close the note if it's open (it was deleted on another device). Returns whether it was.
    #[cfg(feature = "sync")]
    pub fn close_if_open(&self, id: &str) -> bool {
        let mut inner = self.lock();
        if inner.open.as_ref().is_some_and(|o| o.id.as_str() == id) {
            inner.open = None;
            return true;
        }
        false
    }

    /// Save the open note now if it has unsaved edits (on exit and note switch).
    pub fn flush(&self) {
        if let Err(e) = self.lock().flush() {
            eprintln!("mara: saving note failed: {e}");
        }
    }
}

/// Save after a pause in editing, or at least every few seconds during long edits.
pub fn spawn_autosave(state: State) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(200));
            let mut inner = state.lock();
            let due = inner.open.as_ref().is_some_and(|o| {
                o.dirty_since.is_some_and(|since| {
                    o.last_edit.elapsed() >= SAVE_DELAY || since.elapsed() >= SAVE_DELAY * 10
                })
            });
            if due && let Err(e) = inner.flush() {
                eprintln!("mara: autosave failed: {e}");
            }
        }
    });
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct NoteSummary {
    id: String,
    title: String,
    folder: String,
    /// Last edit, Unix milliseconds.
    edited: u64,
}

/// The note holding the look shared between devices (Mara Sync, plan 0025). Note IDs are
/// made of hex digits, so no real note can be called this.
pub const APPEARANCE: &str = "appearance";
/// Notes that sync like others but are never listed (every build shares the notes folder,
/// so the local build hides them too).
pub(crate) const HIDDEN: [&str; 1] = [APPEARANCE];

/// All notes, last edited first.
#[tauri::command]
pub fn list_notes(state: tauri::State<'_, State>) -> Result<Vec<NoteSummary>, String> {
    let inner = state.lock();
    let mut list = inner.store.list().map_err(err)?;
    list.retain(|n| !HIDDEN.contains(&n.id.as_str()));
    // The open note's title and folder may not be saved yet; show the live ones.
    if let Some(open) = &inner.open {
        for n in list.iter_mut().filter(|n| n.id == open.id) {
            n.title = open.note.title();
            n.folder = open.note.folder();
            // An edit waiting to be saved has no time in the index yet.
            if open.dirty_since.is_some() {
                let ago = open.last_edit.elapsed();
                n.edited = (SystemTime::now() - ago)
                    .duration_since(UNIX_EPOCH)
                    .map_or(n.edited, |d| d.as_millis() as u64);
            }
        }
        list.sort_by_key(|n| std::cmp::Reverse(n.edited)); // stable
    }
    Ok(list
        .into_iter()
        .map(|n| NoteSummary {
            id: n.id.as_str().to_owned(),
            title: n.title,
            folder: n.folder,
            edited: n.edited,
        })
        .collect())
}

#[tauri::command]
pub fn create_note(
    state: tauri::State<'_, State>,
    title: String,
    folder: Option<String>,
) -> Result<String, String> {
    let (id, _) = state
        .lock()
        .store
        .create_in(&title, folder.as_deref().unwrap_or(""))
        .map_err(err)?;
    Ok(id.as_str().to_owned())
}

/// Copy a note under a new title, in the same folder; returns the copy's ID.
#[tauri::command]
pub fn duplicate_note(
    state: tauri::State<'_, State>,
    id: String,
    title: String,
) -> Result<String, String> {
    let id = NoteId::parse(&id).map_err(err)?;
    let mut inner = state.lock();
    inner.flush()?; // it may be the open note, with unsaved edits
    let copy = inner.store.duplicate(&id, &title).map_err(err)?;
    Ok(copy.as_str().to_owned())
}

/// Every folder name (with notes or empty), sorted.
#[tauri::command]
pub fn list_folders(state: tauri::State<'_, State>) -> Result<Vec<String>, String> {
    let inner = state.lock();
    let mut names = inner.store.folders().map_err(err)?;
    if let Some(open) = &inner.open {
        let live = open.note.folder();
        if !live.is_empty() && !names.contains(&live) {
            names.push(live);
            names.sort_by_key(|n| (n.to_lowercase(), n.clone()));
        }
    }
    Ok(names)
}

/// Add an (empty) folder; returns its tidied name.
#[tauri::command]
pub fn create_folder(state: tauri::State<'_, State>, name: String) -> Result<String, String> {
    state.lock().store.add_folder(&name).map_err(err)
}

/// Move a note that isn't open to `folder` ("" = top level). The UI moves the open note
/// itself, through its document.
#[tauri::command]
pub fn move_note(state: tauri::State<'_, State>, id: String, folder: String) -> Result<(), String> {
    let id = NoteId::parse(&id).map_err(err)?;
    let inner = state.lock();
    if inner.open_id() == Some(&id) {
        return Err("the open note is moved by the UI".into());
    }
    inner.store.set_folder(&id, &folder).map_err(err)
}

/// Rename a folder: every note in it that isn't open moves to the new name. Returns the
/// tidied new name; the UI moves the open note.
#[tauri::command]
pub fn rename_folder(
    state: tauri::State<'_, State>,
    from: String,
    to: String,
) -> Result<String, String> {
    let to = mara_core::folder_name(&to).map_err(err)?;
    let mut inner = state.lock();
    inner.move_folder_notes(&from, &to)?;
    inner.store.forget_folder(&from).map_err(err)?;
    inner.store.add_folder(&to).map_err(err)?;
    Ok(to)
}

/// Delete a folder. Its notes move to the top level; no note is deleted. The UI moves the
/// open note.
#[tauri::command]
pub fn delete_folder(state: tauri::State<'_, State>, name: String) -> Result<(), String> {
    let mut inner = state.lock();
    inner.move_folder_notes(&name, "")?;
    inner.store.forget_folder(&name).map_err(err)
}

/// Make `id` the open note and return its saved bytes (a Yjs update) for the UI.
#[tauri::command]
pub fn open_note(state: tauri::State<'_, State>, id: String) -> Result<Response, String> {
    let id = NoteId::parse(&id).map_err(err)?;
    let mut inner = state.lock();
    inner.flush()?;
    let (note, file) = inner.store.open_file(&id).map_err(err)?;
    let bytes = note.to_bytes();
    inner.open = Some(Open {
        id,
        note,
        file,
        dirty_since: None,
        last_edit: Instant::now(),
    });
    Ok(Response::new(bytes))
}

/// A command's byte payload. Desktop IPC delivers `Uint8Array`s raw; Android always uses
/// Tauri's `postMessage` path, which turns them into a JSON array of numbers. Accept both.
pub(crate) fn body_bytes(body: &InvokeBody) -> Result<Vec<u8>, String> {
    match body {
        InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        InvokeBody::Json(value) => {
            Vec::<u8>::deserialize(value).map_err(|e| format!("expected bytes: {e}"))
        }
    }
}

/// The open note, if `id` (from a `note-id` header) names it.
fn open_note_mut<'a>(inner: &'a mut Inner, request: &Request<'_>) -> Result<&'a mut Open, String> {
    let id = request
        .headers()
        .get("note-id")
        .and_then(|v| v.to_str().ok())
        .ok_or("missing note-id header")?;
    inner
        .open
        .as_mut()
        .filter(|o| o.id.as_str() == id)
        .ok_or_else(|| "note is not open".to_owned())
}

/// Image types the canvas accepts, recognised by their leading bytes (not by file name).
/// Whether `data` is an image the app shows.
#[cfg(feature = "sync")]
pub fn is_picture(data: &[u8]) -> bool {
    image_mime(data).is_some()
}

pub fn image_mime(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [
            _,
            _,
            _,
            _,
            b'f',
            b't',
            b'y',
            b'p',
            b'a',
            b'v',
            b'i',
            b'f',
            ..,
        ] => Some("image/avif"),
        _ => None,
    }
}

/// Video types the canvas accepts (plan 0016), recognised by their leading bytes.
pub fn video_mime(data: &[u8]) -> Option<&'static str> {
    match data {
        // ISO base media (MP4, MOV, M4V): a `ftyp` box first. HEIF images share the
        // container; their brands are not videos.
        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] if brand.len() >= 4 => match &brand[..4] {
            b"qt  " => Some("video/quicktime"),
            b"M4A " | b"M4B " => Some("audio/mp4"),
            b"heic" | b"heix" | b"mif1" | b"msf1" | b"avif" | b"avis" => None,
            _ => Some("video/mp4"),
        },
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("video/webm"),
        [b'O', b'g', b'g', b'S', ..] => Some("video/ogg"),
        _ => None,
    }
}

/// Audio types the canvas accepts (plan 0017), recognised by their leading bytes. MP4
/// audio (M4A) and Ogg/WebM audio are told apart from video in `video_mime` or not at
/// all: the player plays either.
pub fn audio_mime(data: &[u8]) -> Option<&'static str> {
    match data {
        [b'I', b'D', b'3', ..] => Some("audio/mpeg"),
        // An MPEG audio frame: 11 sync bits, then a valid layer.
        [0xff, b, ..] if b & 0xe0 == 0xe0 && b & 0x06 != 0 => Some("audio/mpeg"),
        [b'f', b'L', b'a', b'C', ..] => Some("audio/flac"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'A',
            b'V',
            b'E',
            ..,
        ] => Some("audio/wav"),
        _ => None,
    }
}

/// Media the canvas shows from a note's blobs: images, videos (plan 0016), audio (0017).
pub fn media_mime(data: &[u8]) -> Option<&'static str> {
    image_mime(data)
        .or_else(|| video_mime(data))
        .or_else(|| audio_mime(data))
}

/// Store an image or video in the open note (raw body = the file's bytes); returns its
/// blob ID.
#[tauri::command]
pub fn add_blob(state: tauri::State<'_, State>, request: Request<'_>) -> Result<String, String> {
    let data = body_bytes(request.body())?;
    if media_mime(&data).is_none() {
        return Err(
            "unsupported type (images: PNG, JPEG, GIF, WebP, AVIF; videos: MP4, MOV, WebM, \
             Ogg; audio: MP3, M4A, FLAC, WAV, Ogg, WebM)"
                .into(),
        );
    }
    let mut inner = state.lock();
    let open = open_note_mut(&mut inner, &request)?;
    let id = open.file.put_blob(&data).map_err(err)?;
    Ok(id.to_hex())
}

/// Serve `mara://localhost/<note-id>/<blob-id>` (the UI's image and video URLs) from the
/// open note. Honours a `Range` header, which video players use to seek. The app's own
/// page (`origin`) may also `fetch` the bytes (copying between notes; videos on Linux,
/// whose player can't read custom schemes: WebKit bug 146351); other origins, such as a
/// video player frame inside a note, may not.
pub fn serve_blob(
    state: &State,
    path: &str,
    range: Option<&str>,
    origin: Option<&str>,
) -> tauri::http::Response<Vec<u8>> {
    let cors = origin.filter(|o| app_origin(o));
    let respond = |status: u16, mime: &str, body: Vec<u8>| {
        let mut res = tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", mime);
        if let Some(o) = cors {
            res = res
                .header("Access-Control-Allow-Origin", o)
                .header("Vary", "Origin");
        }
        res.header("Accept-Ranges", "bytes")
            // Content-addressed: the bytes behind a URL never change.
            .header("Cache-Control", "max-age=31536000, immutable")
            .body(body)
            .expect("static response parts are valid")
    };
    let Some((note, blob)) = parse_blob_path(path) else {
        return respond(400, "text/plain", b"bad image url".to_vec());
    };
    let inner = state.lock();
    let Some(open) = inner
        .open
        .as_ref()
        .filter(|o| o.id.as_str() == note.as_str())
    else {
        return respond(404, "text/plain", b"note not open".to_vec());
    };
    match open.file.blob(&blob) {
        Ok(data) => {
            let mime = media_mime(&data).unwrap_or("application/octet-stream");
            let len = data.len();
            match range.map(|r| byte_range(r, len)) {
                None => respond(200, mime, data),
                Some(Some((start, end))) => {
                    let mut res = respond(206, mime, data[start..=end].to_vec());
                    let value = format!("bytes {start}-{end}/{len}");
                    res.headers_mut()
                        .insert("Content-Range", value.parse().expect("ASCII header value"));
                    res
                }
                Some(None) => {
                    let mut res = respond(416, "text/plain", Vec::new());
                    let value = format!("bytes */{len}");
                    res.headers_mut()
                        .insert("Content-Range", value.parse().expect("ASCII header value"));
                    res
                }
            }
        }
        Err(_) => respond(404, "text/plain", b"no such image".to_vec()),
    }
}

/// Origins of Mara's own page: `tauri://localhost` (Linux, macOS), `http(s)://tauri.localhost`
/// (Windows, Android) and the Vite dev server in debug builds.
fn app_origin(origin: &str) -> bool {
    matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) || (cfg!(debug_assertions) && origin == "http://localhost:1420")
}

/// The inclusive byte range a `Range: bytes=...` header asks for in a body of `len` bytes;
/// None when it can't be served (416). Only the first range of a list is honoured.
fn byte_range(header: &str, len: usize) -> Option<(usize, usize)> {
    let spec = header
        .trim()
        .strip_prefix("bytes=")?
        .split(',')
        .next()?
        .trim();
    let (a, b) = spec.split_once('-')?;
    if len == 0 {
        return None;
    }
    let (start, end) = if a.is_empty() {
        // Suffix: the last N bytes.
        let n: usize = b.parse().ok()?;
        if n == 0 {
            return None;
        }
        (len.saturating_sub(n), len - 1)
    } else {
        let start: usize = a.parse().ok()?;
        let end = if b.is_empty() {
            len - 1
        } else {
            b.parse::<usize>().ok()?.min(len - 1)
        };
        (start, end)
    };
    (start <= end && start < len).then_some((start, end))
}

/// Split `/<note-id>/<blob-id>` into its parts. `convertFileSrc` percent-encodes the path it
/// is given, so the separator usually arrives as `%2F`.
fn parse_blob_path(path: &str) -> Option<(String, BlobId)> {
    let decoded = percent_decode(path.trim_start_matches('/'))?;
    let (note, blob) = decoded.split_once('/')?;
    Some((note.to_owned(), BlobId::from_hex(blob)?))
}

/// Minimal `%XX` decoding (the IDs themselves are plain ASCII).
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Apply one Yjs update from the UI to the open note. The body is the raw update; the
/// `note-id` header guards against an update for a note that is no longer open.
#[tauri::command]
pub fn apply_update(state: tauri::State<'_, State>, request: Request<'_>) -> Result<(), String> {
    let update = body_bytes(request.body())?;
    let mut inner = state.lock();
    let open = open_note_mut(&mut inner, &request)?;
    open.note.apply_update(&update).map_err(err)?;
    open.file.push_update(update);
    let now = Instant::now();
    open.last_edit = now;
    open.dirty_since.get_or_insert(now);
    #[cfg(feature = "sync")]
    crate::sync::nudge();
    Ok(())
}

#[tauri::command]
pub fn delete_note(state: tauri::State<'_, State>, id: String) -> Result<(), String> {
    let id = NoteId::parse(&id).map_err(err)?;
    let mut inner = state.lock();
    if inner.open.as_ref().is_some_and(|o| o.id == id) {
        inner.open = None;
    }
    inner.store.delete(&id).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "1f906636d612ad22b4a513c555949824033b0522151a7daf90623972cfe6bc28";

    #[test]
    fn blob_path_plain_and_percent_encoded() {
        // What convertFileSrc actually produces on WebKitGTK: the "/" arrives as %2F.
        for path in [
            format!("/abc123/{HEX}"),
            format!("/abc123%2F{HEX}"),
            format!("/abc123%2f{HEX}"),
        ] {
            let (note, blob) = parse_blob_path(&path).expect(&path);
            assert_eq!(note, "abc123");
            assert_eq!(blob.to_hex(), HEX);
        }
    }

    #[test]
    fn blob_path_rejects_junk() {
        for path in ["/", "/abc", "/abc/zz", "/abc%2", "/abc%zz/x"] {
            assert!(parse_blob_path(path).is_none(), "{path}");
        }
    }

    #[test]
    fn body_bytes_accepts_raw_and_android_json() {
        assert_eq!(
            body_bytes(&InvokeBody::Raw(vec![1, 2, 255])).unwrap(),
            vec![1, 2, 255]
        );
        // What Android's postMessage IPC delivers for a Uint8Array.
        let json = InvokeBody::Json(vec![1u8, 2, 255].into());
        assert_eq!(body_bytes(&json).unwrap(), vec![1, 2, 255]);
        let bad = InvokeBody::Json("not bytes".into());
        assert!(body_bytes(&bad).is_err());
    }

    #[test]
    fn image_types_sniffed_by_content() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_mime(b"<svg xmlns="), None);
        assert_eq!(image_mime(b"hello"), None);
    }

    #[test]
    fn video_types_sniffed_by_content() {
        assert_eq!(
            video_mime(b"\0\0\0\x20ftypisom\0\0\x02\0"),
            Some("video/mp4")
        );
        assert_eq!(
            video_mime(b"\0\0\0\x14ftypqt  \0\0\0\0"),
            Some("video/quicktime")
        );
        assert_eq!(
            video_mime(&[0x1a, 0x45, 0xdf, 0xa3, 0x9f]),
            Some("video/webm")
        );
        assert_eq!(video_mime(b"OggS\0\x02"), Some("video/ogg"));
        // HEIF/AVIF images use the same container; they are not videos.
        assert_eq!(video_mime(b"\0\0\0\x18ftypheic\0\0\0\0"), None);
        assert_eq!(video_mime(b"\0\0\0\x18ftyp"), None);
        assert_eq!(media_mime(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
        assert_eq!(media_mime(b"hello"), None);
    }

    #[test]
    fn audio_types_sniffed_by_content() {
        assert_eq!(audio_mime(b"ID3\x04\0\0"), Some("audio/mpeg"));
        assert_eq!(audio_mime(&[0xff, 0xfb, 0x90, 0x64]), Some("audio/mpeg"));
        assert_eq!(audio_mime(b"fLaC\0\0\0\x22"), Some("audio/flac"));
        assert_eq!(audio_mime(b"RIFF\x24\0\0\0WAVEfmt "), Some("audio/wav"));
        assert_eq!(video_mime(b"\0\0\0\x20ftypM4A \0\0\0\0"), Some("audio/mp4"));
        // JPEG starts with 0xff 0xd8: not an MPEG frame.
        assert_eq!(audio_mime(&[0xff, 0xd8, 0xff, 0xe0]), None);
        assert_eq!(media_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(audio_mime(b"RIFF\0\0\0\0WEBPVP8 "), None);
    }

    #[test]
    fn only_the_app_may_fetch_blobs() {
        assert!(app_origin("tauri://localhost"));
        assert!(app_origin("http://tauri.localhost"));
        assert!(!app_origin("https://www.youtube-nocookie.com"));
        assert!(!app_origin("null"));
    }

    #[test]
    fn byte_ranges() {
        assert_eq!(byte_range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(byte_range("bytes=2-5", 10), Some((2, 5)));
        assert_eq!(byte_range("bytes=8-99", 10), Some((8, 9)));
        assert_eq!(byte_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(byte_range("bytes=-30", 10), Some((0, 9)));
        assert_eq!(byte_range("bytes=0-1, 4-5", 10), Some((0, 1)));
        assert_eq!(byte_range("bytes=10-", 10), None);
        assert_eq!(byte_range("bytes=5-2", 10), None);
        assert_eq!(byte_range("bytes=-0", 10), None);
        assert_eq!(byte_range("items=0-1", 10), None);
        assert_eq!(byte_range("bytes=0-", 0), None);
    }
}
