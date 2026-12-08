//! The look shared between a user's devices (plan 0025; `mara-sync` only). It lives in a
//! hidden note, `appearance`, so it syncs like any note: through the server (encrypted on
//! encrypted accounts) and between nearby devices, with no protocol of its own. The theme
//! is a JSON string in the note's `appearance` map; each backdrop picture is a blob, kept
//! by an entry in `items` naming it (as compaction keeps only referenced blobs). The note
//! list never shows it (`notes::HIDDEN`).

use std::path::PathBuf;
use std::sync::OnceLock;

use mara_core::yrs::{Map, MapPrelim, ReadTxn, Transact};
use mara_core::{BlobId, NoteFile, NoteId, NoteStore};
use serde::Serialize;
use tauri::ipc::{Request, Response};

use crate::notes::{self, body_bytes};
use crate::sync::NOTES_LOCK;

static NOTES_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Called at start with the notes folder.
pub fn init(notes_dir: PathBuf) {
    let _ = NOTES_DIR.set(notes_dir);
}

fn open() -> Result<(mara_core::Note, NoteFile), String> {
    let dir = NOTES_DIR.get().ok_or("not started")?;
    let store = NoteStore::open(dir).map_err(|e| e.to_string())?;
    let id = NoteId::parse(notes::APPEARANCE).map_err(|e| e.to_string())?;
    store.ensure(&id).map_err(|e| e.to_string())?;
    store.open_file(&id).map_err(|e| e.to_string())
}

/// The synced look: the theme as the UI saved it, and the pictures it names.
#[derive(Serialize)]
pub struct Synced {
    theme: String,
}

/// The synced look, or None when no device has shared one yet.
#[tauri::command]
pub fn appearance_get() -> Result<Option<Synced>, String> {
    let _lock = NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = NOTES_DIR.get().ok_or("not started")?;
    let id = NoteId::parse(notes::APPEARANCE).map_err(|e| e.to_string())?;
    if !NoteStore::open(dir).map_err(|e| e.to_string())?.exists(&id) {
        return Ok(None);
    }
    let (note, _) = open()?;
    let doc = note.doc();
    let map = doc.get_or_insert_map("appearance");
    let txn = doc.transact();
    Ok(map.get(&txn, "theme").map(|v| Synced {
        theme: v.to_string(&txn),
    }))
}

/// A synced picture's bytes (`blob`: its hex ID, as the synced theme names it).
#[tauri::command]
pub fn appearance_picture(blob: String) -> Result<Response, String> {
    let _lock = NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let id = BlobId::from_hex(&blob).ok_or("bad picture ID")?;
    let (_, file) = open()?;
    // Pictures arrive after the note that names them: missing until the next sync pass.
    let bytes = file
        .blob(&id)
        .map_err(|_| "that picture hasn't arrived yet".to_string())?;
    Ok(Response::new(bytes))
}

/// Share a picture (raw body: its bytes); returns its hex ID for the theme to name.
#[tauri::command]
pub fn appearance_add_picture(request: Request<'_>) -> Result<String, String> {
    add_picture(&body_bytes(request.body())?)
}

fn add_picture(data: &[u8]) -> Result<String, String> {
    if !notes::is_picture(data) {
        return Err("not a picture".into());
    }
    let _lock = NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (note, mut file) = open()?;
    let id = file.put_blob(data).map_err(|e| e.to_string())?;
    let hex = id.to_hex();
    let doc = note.doc();
    let items = doc.get_or_insert_map("items");
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        if items.get(&txn, &hex).is_none() {
            items.insert(
                &mut txn,
                hex.clone(),
                MapPrelim::from([("blob", hex.clone())]),
            );
        }
    }
    file.push_update(doc.transact().encode_diff_v1(&before));
    file.flush().map_err(|e| e.to_string())?;
    Ok(hex)
}

/// Share the look (`theme`: the UI's JSON, naming pictures by the IDs
/// `appearance_add_picture` gave). Pictures it no longer names are let go.
#[tauri::command]
pub fn appearance_put(theme: String, pictures: Vec<String>) -> Result<(), String> {
    {
        let _lock = NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (note, mut file) = open()?;
        let doc = note.doc();
        let map = doc.get_or_insert_map("appearance");
        let items = doc.get_or_insert_map("items");
        let before = doc.transact().state_vector();
        {
            let mut txn = doc.transact_mut();
            let unchanged = map
                .get(&txn, "theme")
                .is_some_and(|v| v.to_string(&txn) == theme);
            if !unchanged {
                map.insert(&mut txn, "theme", theme);
            }
            let gone: Vec<String> = items
                .keys(&txn)
                .filter(|k| !pictures.iter().any(|p| p == k))
                .map(str::to_owned)
                .collect();
            for k in gone {
                items.remove(&mut txn, &k);
            }
        }
        let update = doc.transact().encode_diff_v1(&before);
        if update.len() > 2 {
            file.push_update(update);
            file.flush().map_err(|e| e.to_string())?;
        }
    }
    crate::sync::nudge();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 1, 2, 3, 4];

    #[test]
    fn the_look_round_trips_and_unnamed_pictures_are_let_go() {
        let dir = std::env::temp_dir().join(format!("mara-appearance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        init(dir.clone());
        assert!(appearance_get().unwrap().is_none(), "nothing shared yet");
        assert!(add_picture(b"not a picture").is_err());
        let blob = add_picture(PNG).unwrap();
        appearance_put(
            format!(r#"{{"base":"dark","blob":"{blob}"}}"#),
            vec![blob.clone()],
        )
        .unwrap();
        let got = appearance_get().unwrap().unwrap();
        assert!(got.theme.contains(&blob));
        let (note, file) = open().unwrap();
        let id = BlobId::from_hex(&blob).unwrap();
        assert_eq!(file.blob(&id).unwrap(), PNG);
        assert!(
            note.referenced_blobs().contains(&id),
            "kept through compaction"
        );
        // A theme without the picture lets it go.
        appearance_put(r#"{"base":"dark"}"#.into(), vec![]).unwrap();
        let (note, _) = open().unwrap();
        assert!(note.referenced_blobs().is_empty());
        // Hidden from the note list (shared by both builds).
        let store = NoteStore::open(&dir).unwrap();
        let listed = store.list().unwrap();
        assert!(listed.iter().any(|n| n.id.as_str() == notes::APPEARANCE));
        assert!(notes::HIDDEN.contains(&notes::APPEARANCE));
    }
}
