//! Keep syncing in the tray (plan 0020 step 5; mara-sync on desktop only). Off by default:
//! when the user turns it on, closing the window hides it and Mara Sync keeps syncing
//! (server and nearby) until "Quit" in the tray menu.
//!
//! The setting is a file, `sync/tray`, present when on. On Linux the tray needs the
//! AppIndicator library, loaded at run time; the crate panics if it's missing, so the tray
//! is built only once the option is on, and a failure turns the option off with a message.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};

pub struct Tray {
    file: PathBuf,
    on: AtomicBool,
    icon: Mutex<Option<TrayIcon>>,
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn build(app: &AppHandle) -> Result<TrayIcon, String> {
    let open = MenuItem::with_id(app, "open", "Open Mara Sync", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let quit =
        MenuItem::with_id(app, "quit", "Quit", true, None::<&str>).map_err(|e| e.to_string())?;
    let menu = Menu::with_items(app, &[&open, &quit]).map_err(|e| e.to_string())?;
    let mut b = TrayIconBuilder::with_id("mara-sync")
        .tooltip("Mara Sync")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    let app = app.clone();
    // The AppIndicator library is loaded here on Linux; a missing one panics.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || b.build(&app)))
        .map_err(|_| {
            "The tray isn't available on this desktop (on Linux it needs libayatana-appindicator)."
                .to_owned()
        })?
        .map_err(|e| e.to_string())
}

impl Tray {
    /// Show or hide the icon. Built once, then only hidden: on Linux a second icon under
    /// the same id collides with the hidden first one and never shows.
    fn set_icon(&self, app: &AppHandle, on: bool) -> Result<(), String> {
        let mut icon = self.icon.lock().unwrap();
        match icon.as_ref() {
            Some(t) => t.set_visible(on).map_err(|e| e.to_string()),
            None if on => {
                *icon = Some(build(app)?);
                Ok(())
            }
            None => Ok(()),
        }
    }
}

/// Set up at app start: the tray if the option is on, and hide-on-close.
pub fn start(app: &AppHandle, sync_dir: PathBuf) {
    let file = sync_dir.join("tray");
    let tray = Tray {
        on: AtomicBool::new(file.exists()),
        file,
        icon: Mutex::new(None),
    };
    if tray.on.load(Ordering::Relaxed) && tray.set_icon(app, true).is_err() {
        tray.on.store(false, Ordering::Relaxed);
    }
    app.manage(tray);
    if let Some(w) = app.get_webview_window("main") {
        let handle = app.clone();
        let win = w.clone();
        w.on_window_event(move |e| {
            if let WindowEvent::CloseRequested { api, .. } = e
                && handle.state::<Tray>().on.load(Ordering::Relaxed)
            {
                // Save the open note now, as quitting would.
                handle.state::<crate::notes::State>().flush();
                api.prevent_close();
                let _ = win.hide();
            }
        });
    }
}

/// The option's state; `on` changes it first. Android's counterpart: `background.rs`.
#[tauri::command]
pub fn sync_background(app: AppHandle, on: Option<bool>) -> Result<Option<bool>, String> {
    let tray = app.state::<Tray>();
    if let Some(on) = on {
        tray.set_icon(&app, on)?;
        if on {
            if let Some(dir) = tray.file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&tray.file, b"").map_err(|e| e.to_string())?;
        } else {
            let _ = std::fs::remove_file(&tray.file);
        }
        tray.on.store(on, Ordering::Relaxed);
    }
    Ok(Some(tray.on.load(Ordering::Relaxed)))
}
