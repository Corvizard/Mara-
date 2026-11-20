//! Note commands for the UI, plus autosave.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use mara_core::{Note, NoteId, NoteStore};
use serde::Serialize;
use tauri::ipc::{InvokeBody, Request, Response};

/// Save once editing has paused this long.
const SAVE_DELAY: Duration = Duration::from_millis(500);

struct Open {
    id: NoteId,
    note: Note,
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
        if let Some(open) = self.open.as_mut().filter(|o| o.dirty_since.is_some()) {
            self.store.save(&open.id, &open.note).map_err(err)?;
            open.dirty_since = None;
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
}

#[tauri::command]
pub fn list_notes(state: tauri::State<'_, State>) -> Result<Vec<NoteSummary>, String> {
    let inner = state.lock();
    let mut list = inner.store.list().map_err(err)?;
    // The open note's title may not be saved yet; show the live one.
    if let Some(open) = &inner.open {
        for n in list.iter_mut().filter(|n| n.id == open.id) {
            n.title = open.note.title();
        }
    }
    Ok(list
        .into_iter()
        .map(|n| NoteSummary {
            id: n.id.as_str().to_owned(),
            title: n.title,
        })
        .collect())
}

#[tauri::command]
pub fn create_note(state: tauri::State<'_, State>, title: String) -> Result<String, String> {
    let (id, _) = state.lock().store.create(&title).map_err(err)?;
    Ok(id.as_str().to_owned())
}

/// Make `id` the open note and return its saved bytes (a Yjs update) for the UI.
#[tauri::command]
pub fn open_note(state: tauri::State<'_, State>, id: String) -> Result<Response, String> {
    let id = NoteId::parse(&id).map_err(err)?;
    let mut inner = state.lock();
    inner.flush()?;
    let note = inner.store.load(&id).map_err(err)?;
    let bytes = note.to_bytes();
    inner.open = Some(Open {
        id,
        note,
        dirty_since: None,
        last_edit: Instant::now(),
    });
    Ok(Response::new(bytes))
}

/// Apply one Yjs update from the UI to the open note. The body is the raw update; the
/// `note-id` header guards against an update for a note that is no longer open.
#[tauri::command]
pub fn apply_update(state: tauri::State<'_, State>, request: Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(update) = request.body() else {
        return Err("expected a raw Yjs update".into());
    };
    let id = request
        .headers()
        .get("note-id")
        .and_then(|v| v.to_str().ok())
        .ok_or("missing note-id header")?;
    let mut inner = state.lock();
    let open = inner
        .open
        .as_mut()
        .filter(|o| o.id.as_str() == id)
        .ok_or("note is not open")?;
    open.note.apply_update(update).map_err(err)?;
    let now = Instant::now();
    open.last_edit = now;
    open.dirty_since.get_or_insert(now);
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
