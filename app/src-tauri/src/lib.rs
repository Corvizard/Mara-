//! Mara app shell. Default build is `mara`; with feature `sync` it is `mara-sync` (ADR 0007).
//!
//! The UI holds the live Yjs doc and streams each update here; Rust keeps a `yrs` copy of
//! the open note and saves it after a short pause in editing (ADR 0008).

// Links the sync client into the mara-sync build; it is wired up in its own plan.
#[cfg(feature = "sync")]
use mara_sync as _;

mod notes;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // Shared by every build so notes carry over between mara and mara-sync
            // (their app identifiers, and so their default data dirs, differ).
            let dir = app.path().data_dir()?.join("mara").join("notes");
            let state = notes::State::open(dir)?;
            notes::spawn_autosave(state.clone());
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            notes::list_notes,
            notes::create_note,
            notes::open_note,
            notes::apply_update,
            notes::delete_note,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Mara")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<notes::State>().flush();
            }
        });
}
