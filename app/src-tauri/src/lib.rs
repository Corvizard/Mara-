//! Mara app shell. Default build is `mara`; with feature `sync` it is `mara-sync` (ADR 0007).

// Links the sync client into the mara-sync build; it is wired up in its own plan.
#[cfg(feature = "sync")]
use mara_sync as _;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Mara");
}
