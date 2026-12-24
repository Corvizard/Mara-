//! Pasted and dropped media on Linux, read through GTK (plan 0031). WebKitGTK withholds
//! them from the page: images on the clipboard in the version our AppImage bundles, files
//! from a file manager in every version (WebKit bugs 325114, 323277).
//!
//! The page asks what was pasted or dropped, then reads it by index. It never supplies a
//! path, so it can only reach files the user just pasted or dropped.

use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use gtk::gdk;
use gtk::prelude::*;
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, async_runtime};

enum Source {
    File(PathBuf),
    Bytes(Vec<u8>),
}

#[derive(Default)]
struct Inner {
    /// Files of the drag now over the window (or just dropped).
    dragged: Vec<PathBuf>,
    /// What the page was last told about; `native_media_read` indexes into it.
    offered: Vec<Source>,
}

#[derive(Default)]
pub struct NativeMedia(Mutex<Inner>);

impl NativeMedia {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// One pasted or dropped thing, as the page sees it.
#[derive(Serialize)]
pub struct Offer {
    name: String,
    /// From the first bytes; empty when it isn't an image, video or audio file.
    mime: &'static str,
    size: u64,
}

impl Source {
    fn offer(&self) -> Offer {
        match self {
            Source::File(p) => Offer {
                name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                mime: crate::files::mime_of(p).unwrap_or(""),
                size: fs::metadata(p).map_or(0, |m| m.len()),
            },
            Source::Bytes(b) => Offer {
                name: String::new(),
                mime: crate::notes::media_mime(b).unwrap_or(""),
                size: b.len() as u64,
            },
        }
    }
}

/// The local files among `uris` (web addresses and folders are left out).
fn local_files<S: AsRef<str>>(uris: &[S]) -> Vec<PathBuf> {
    uris.iter()
        .filter_map(|u| gtk::glib::filename_from_uri(u.as_ref()).ok())
        .filter(|(_, host)| host.is_none())
        .map(|(path, _)| path)
        .filter(|p| p.is_file())
        .collect()
}

/// Remember which files each drag from another app carries.
pub fn watch_drags(app: &tauri::App) -> tauri::Result<()> {
    app.manage(NativeMedia::default());
    let handle = app.handle().clone();
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    window.with_webview(move |webview| {
        webview
            .inner()
            .connect_drag_data_received(move |_, ctx, _, _, data, _, _| {
                if data.target().name() != "text/uri-list" {
                    return;
                }
                // A drag that started in Mara's own page could name any file: not a grant.
                let ours = ctx.drag_get_source_widget().is_some();
                handle.state::<NativeMedia>().lock().dragged = if ours {
                    Vec::new()
                } else {
                    local_files(&data.uris())
                };
            });
    })
}

/// Read the clipboard: copied files, else an image. Runs on the GTK thread.
fn read_clipboard(done: impl FnOnce(Vec<Source>) + 'static) {
    let clipboard = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    clipboard.request_uris(move |clipboard, uris| {
        let files = local_files(uris);
        if !files.is_empty() {
            return done(files.into_iter().map(Source::File).collect());
        }
        // The PNG as it was copied; decoding and re-encoding is only for apps that offer
        // some other format.
        clipboard.request_contents(&gdk::Atom::intern("image/png"), move |clipboard, data| {
            let png = data.data();
            if crate::notes::image_mime(&png).is_some() {
                return done(vec![Source::Bytes(png)]);
            }
            clipboard.request_image(move |_, image| {
                let png = image.and_then(|i| i.save_to_bufferv("png", &[]).ok());
                done(png.map(Source::Bytes).into_iter().collect());
            });
        });
    });
}

/// What the user just pasted (`from` = "clipboard") or dropped ("drop").
#[tauri::command]
pub async fn native_media(app: AppHandle, from: String) -> Result<Vec<Offer>, String> {
    let found = if from == "drop" {
        let dragged = std::mem::take(&mut app.state::<NativeMedia>().lock().dragged);
        dragged.into_iter().map(Source::File).collect()
    } else {
        let (tx, mut rx) = async_runtime::channel(1);
        app.run_on_main_thread(move || {
            read_clipboard(move |found| {
                let _ = tx.try_send(found);
            });
        })
        .map_err(|e| e.to_string())?;
        rx.recv().await.unwrap_or_default()
    };
    let offers = found.iter().map(Source::offer).collect();
    app.state::<NativeMedia>().lock().offered = found;
    Ok(offers)
}

/// The bytes of one offered thing.
#[tauri::command]
pub async fn native_media_read(app: AppHandle, index: usize) -> Result<Response, String> {
    let path = match app.state::<NativeMedia>().lock().offered.get(index) {
        Some(Source::Bytes(b)) => return Ok(Response::new(b.clone())),
        Some(Source::File(p)) => p.clone(),
        None => return Err("nothing to read".into()),
    };
    if crate::files::mime_of(&path).is_none() {
        return Err("not an image, video or audio file".into());
    }
    fs::read(path).map(Response::new).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_existing_local_files_count() {
        let dir = std::env::temp_dir().join(format!("mara-drop-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a cat.png");
        fs::write(&file, b"x").unwrap();
        let uri = |p: &std::path::Path| format!("file://{}", p.display()).replace(' ', "%20");
        let uris = [
            uri(&file),
            uri(&dir),
            uri(&dir.join("gone.png")),
            "https://example.com/a.png".into(),
            "file://elsewhere/a.png".into(),
        ];
        assert_eq!(local_files(&uris), vec![file]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
