//! Mara app shell. Default build is `mara`; with feature `sync` it is `mara-sync` (ADR 0007).
//!
//! The UI holds the live Yjs doc and streams each update here; Rust keeps a `yrs` copy of
//! the open note and saves it after a short pause in editing (ADR 0008).

#[cfg(feature = "sync")]
mod appearance;
mod export;
mod files;
mod fonts;
#[cfg(target_os = "linux")]
mod native_media;
#[cfg(feature = "sync")]
mod nearby;
mod notes;
#[cfg(feature = "sync")]
mod sync;
#[cfg(feature = "sync")]
mod sync_log;
#[cfg(all(feature = "sync", desktop))]
mod tray;
/// Phones have no tray; a background service does the same job (plan 0020 step 6).
#[cfg(all(feature = "sync", mobile))]
#[path = "background.rs"]
mod tray;

use tauri::Manager;

/// Where notes (and, in mara-sync, sync state) live: `<data dir>/mara`, shared by every
/// build so notes carry over between mara and mara-sync (their app identifiers, and so
/// their default data dirs, differ). Debug builds honour `MARA_DATA_DIR`, so two instances
/// can run side by side for sync testing.
fn data_root(app: &tauri::App) -> tauri::Result<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("MARA_DATA_DIR") {
        return Ok(dir.into());
    }
    Ok(app.path().data_dir()?.join("mara"))
}

#[cfg(not(feature = "sync"))]
fn handlers() -> impl Fn(tauri::ipc::Invoke) -> bool {
    tauri::generate_handler![
        notes::list_notes,
        notes::create_note,
        notes::duplicate_note,
        notes::open_note,
        notes::apply_update,
        notes::add_blob,
        notes::delete_note,
        notes::list_folders,
        notes::create_folder,
        notes::move_note,
        notes::rename_folder,
        notes::delete_folder,
        fonts::list_fonts,
        files::link_file,
        files::file_status,
        files::read_file,
        files::open_file,
        files::locate_file,
        files::media_folder,
        files::choose_media_folder,
        export::export_save,
        #[cfg(target_os = "linux")]
        native_media::native_media,
        #[cfg(target_os = "linux")]
        native_media::native_media_read,
    ]
}

#[cfg(feature = "sync")]
fn handlers() -> impl Fn(tauri::ipc::Invoke) -> bool {
    tauri::generate_handler![
        notes::list_notes,
        notes::create_note,
        notes::duplicate_note,
        notes::open_note,
        notes::apply_update,
        notes::add_blob,
        notes::delete_note,
        notes::list_folders,
        notes::create_folder,
        notes::move_note,
        notes::rename_folder,
        notes::delete_folder,
        fonts::list_fonts,
        files::link_file,
        files::file_status,
        files::read_file,
        files::open_file,
        files::locate_file,
        files::media_folder,
        files::choose_media_folder,
        export::export_save,
        #[cfg(target_os = "linux")]
        native_media::native_media,
        #[cfg(target_os = "linux")]
        native_media::native_media_read,
        sync::sync_status,
        sync::sync_connect,
        sync::sync_signup_mode,
        sync::sync_sign_up,
        sync::sync_verify_email,
        sync::sync_new_email_code,
        sync::sync_check_request,
        appearance::appearance_get,
        appearance::appearance_picture,
        appearance::appearance_add_picture,
        appearance::appearance_put,
        sync::sync_cancel_request,
        sync::sync_now,
        sync::sync_settings,
        sync::sync_set_interval,
        sync_log::sync_log,
        sync_log::sync_log_clear,
        sync::sync_disconnect,
        sync::sync_change_password,
        sync::sync_new_recovery_code,
        sync::sync_recover,
        nearby::nearby_status,
        nearby::nearby_pair_start,
        nearby::nearby_pair_stop,
        nearby::nearby_join,
        nearby::nearby_rename,
        nearby::nearby_remove,
        nearby::nearby_leave,
        tray::sync_background,
    ]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // mara-sync: Android 17's local-network permission, for a home server or nearby
    // devices (plan 0020).
    #[cfg(feature = "sync")]
    let builder = builder.plugin(tauri_plugin_mara_nearby::init());
    builder
        // Links open in the system browser; local files are picked by path (plan 0016).
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        // Export (plan 0019): writes where the save dialog points, also Android content:// URIs.
        .plugin(tauri_plugin_fs::init())
        // A dropped file must never replace the app: no page of ours lives at file://.
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("no-file-navigation")
                .on_navigation(|_, url| url.scheme() != "file")
                .build(),
        )
        // Audio notes (plan 0017): the page asks for the microphone only when you press
        // Start recording. WebKitGTK denies every request unless the app answers; nothing
        // else is granted. Note frames (YouTube, Vimeo) aren't delegated the microphone.
        .on_permission_request(|_, kind| match kind {
            tauri::webview::PermissionKind::Microphone => tauri::webview::PermissionResponse::Allow,
            _ => tauri::webview::PermissionResponse::Default,
        })
        // Image and video URLs from the canvas: mara://localhost/<note>/<blob> (ADR 0009).
        .register_uri_scheme_protocol("mara", |ctx, request| {
            notes::serve_blob(
                &ctx.app_handle().state::<notes::State>(),
                request.uri().path(),
                request.headers().get("range").and_then(|v| v.to_str().ok()),
                request
                    .headers()
                    .get("origin")
                    .and_then(|v| v.to_str().ok()),
            )
        })
        .setup(|app| {
            let base = data_root(app)?;
            let state = notes::State::open(base.join("notes"))?;
            // Local files (plan 0016): desktop only for 1.0; no home folder (Android) is fine.
            let home = app.path().home_dir().unwrap_or_else(|_| base.clone());
            app.manage(files::Files::open(&base, &home));
            #[cfg(target_os = "linux")]
            native_media::watch_drags(app)?;
            notes::spawn_autosave(state.clone());
            app.manage(state);
            #[cfg(feature = "sync")]
            sync::start(app.handle(), base.join("sync"), base.join("notes"));
            #[cfg(feature = "sync")]
            appearance::init(base.join("notes"));
            #[cfg(feature = "sync")]
            nearby::start(
                app.handle(),
                base.join("sync").join("nearby"),
                base.join("notes"),
            );
            #[cfg(feature = "sync")]
            tray::start(app.handle(), base.join("sync"));
            Ok(())
        })
        .invoke_handler(handlers())
        .build(tauri::generate_context!())
        .expect("error while building Mara")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<notes::State>().flush();
            }
        });
}
