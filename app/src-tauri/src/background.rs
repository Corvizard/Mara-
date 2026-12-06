//! Keep syncing in the background on phones (plan 0020 step 6; mara-sync on Android).
//! Off by default; when on, a foreground service (in `plugins/nearby`) keeps the process
//! running so server and nearby sync carry on. The desktop counterpart is `tray.rs`.
//!
//! The setting is a file, `sync/background`, present when on.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

pub struct Background(PathBuf);

/// At app start: restart the service if the option is on (the app is in the foreground
/// now, which Android requires for starting one).
pub fn start(app: &AppHandle, sync_dir: PathBuf) {
    let file = sync_dir.join("background");
    if file.exists() {
        let app2 = app.clone();
        std::thread::spawn(move || {
            if tauri_plugin_mara_nearby::set_background(&app2, true).is_err() {
                eprintln!("background sync couldn't start");
            }
        });
    }
    app.manage(Background(file));
}

/// The option's state; `on` changes it first.
#[tauri::command(async)]
pub fn sync_background(app: AppHandle, on: Option<bool>) -> Result<Option<bool>, String> {
    let file = app.state::<Background>().0.clone();
    if let Some(on) = on {
        tauri_plugin_mara_nearby::set_background(&app, on)?;
        if on {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&file, b"").map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&file);
        }
    }
    Ok(Some(file.exists()))
}
