//! Note commands for the UI, plus autosave.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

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

/// All notes, last edited first.
#[tauri::command]
pub fn list_notes(state: tauri::State<'_, State>) -> Result<Vec<NoteSummary>, String> {
    let inner = state.lock();
    let mut list = inner.store.list().map_err(err)?;
    // The open note's title and folder may not be saved yet; show the live ones.
    if let Some(open) = &inner.open {
        for n in list.iter_mut().filter(|n| n.id == open.id) {
            n.title = open.note.title();
            n.folder = open.note.folder();
        }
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
fn body_bytes(body: &InvokeBody) -> Result<Vec<u8>, String> {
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

/// Store an image in the open note (raw body = the file's bytes); returns its blob ID.
#[tauri::command]
pub fn add_blob(state: tauri::State<'_, State>, request: Request<'_>) -> Result<String, String> {
    let data = body_bytes(request.body())?;
    if image_mime(&data).is_none() {
        return Err("unsupported image type (PNG, JPEG, GIF, WebP and AVIF work)".into());
    }
    let mut inner = state.lock();
    let open = open_note_mut(&mut inner, &request)?;
    let id = open.file.put_blob(&data).map_err(err)?;
    Ok(id.to_hex())
}

/// Serve `mara://localhost/<note-id>/<blob-id>` (the UI's image URLs) from the open note.
pub fn serve_blob(state: &State, path: &str) -> tauri::http::Response<Vec<u8>> {
    let respond = |status: u16, mime: &str, body: Vec<u8>| {
        tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", mime)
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
            let mime = image_mime(&data).unwrap_or("application/octet-stream");
            respond(200, mime, data)
        }
        Err(_) => respond(404, "text/plain", b"no such image".to_vec()),
    }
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
}
