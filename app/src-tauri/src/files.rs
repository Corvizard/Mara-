//! Local files linked from notes (plan 0016 step 3, ADR 0018). A note stores only a
//! reference (`fid`, plus the path relative to the media folder when the file is in it, its
//! name and size); each device resolves it to a path of its own. The page never hands Rust
//! a path: files are picked with Rust's own dialog, and only picked or resolved files can
//! be read or opened. The per-device list is `local-files.tsv` in the app's data folder
//! (never synced).

use std::collections::HashMap;
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::ipc::Response;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// Larger files aren't loaded into the page (it must hold them in memory to play them:
/// WebKit bug 146351); "Open" still opens them in their own app.
const MAX_INLINE: u64 = 200 * 1024 * 1024;

pub struct Files(Mutex<Inner>);

struct Inner {
    list: PathBuf,
    media: PathBuf,
    paths: HashMap<String, PathBuf>,
}

/// What a note stores about a linked file.
#[derive(Serialize)]
pub struct Linked {
    fid: String,
    rel: Option<String>,
    name: String,
    size: u64,
    /// `image`, `video`, `audio` or `other`, from the file's first bytes.
    kind: &'static str,
}

impl Files {
    /// Load the device's list; `home` gives the default media folder (`~/Mara media`).
    pub fn open(data: &Path, home: &Path) -> Files {
        let list = data.join("local-files.tsv");
        let mut media = home.join("Mara media");
        let mut paths = HashMap::new();
        for line in fs::read_to_string(&list).unwrap_or_default().lines() {
            match line.split_once('\t') {
                Some(("media", p)) => media = PathBuf::from(p),
                Some((fid, p)) => {
                    paths.insert(fid.to_owned(), PathBuf::from(p));
                }
                None => {}
            }
        }
        Files(Mutex::new(Inner { list, media, paths }))
    }
}

impl Inner {
    fn save(&self) -> Result<(), String> {
        let mut out = format!("media\t{}\n", self.media.display());
        for (fid, p) in &self.paths {
            out.push_str(&format!("{fid}\t{}\n", p.display()));
        }
        if let Some(dir) = self.list.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&self.list, out).map_err(|e| e.to_string())
    }

    fn register(&mut self, path: &Path) -> Result<Linked, String> {
        let text = path.to_str().ok_or("unsupported file name")?;
        if text.contains(['\t', '\n']) {
            return Err("unsupported file name".into());
        }
        let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
        let mut hasher = RandomState::new().build_hasher();
        hasher.write(text.as_bytes());
        let fid = format!("{:016x}", hasher.finish());
        let linked = Linked {
            fid: fid.clone(),
            rel: relative(&self.media, path),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size,
            kind: kind_of(path),
        };
        self.paths.insert(fid, path.to_owned());
        self.save()?;
        Ok(linked)
    }

    /// This device's path for a linked file, if it has one with the right size.
    fn resolve(&mut self, fid: &str, rel: Option<&str>, size: u64) -> Option<PathBuf> {
        let ok = |p: &Path| fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == size);
        if let Some(p) = self.paths.get(fid).filter(|p| ok(p)) {
            return Some(p.clone());
        }
        let p = under(&self.media, rel?)?;
        if !ok(&p) {
            return None;
        }
        self.paths.insert(fid.to_owned(), p.clone());
        let _ = self.save();
        Some(p)
    }
}

/// `path` relative to `media` with `/` separators, if it is inside it.
fn relative(media: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(media).ok()?;
    let parts: Vec<String> = rest
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// `media/rel`, refusing anything that could step outside the media folder.
fn under(media: &Path, rel: &str) -> Option<PathBuf> {
    let mut p = media.to_owned();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            return None;
        }
        p.push(part);
    }
    Some(p)
}

fn kind_of(path: &Path) -> &'static str {
    let mut head = [0u8; 64];
    let n = fs::File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    let head = &head[..n];
    if crate::notes::image_mime(head).is_some() {
        "image"
    } else if let Some(m) = crate::notes::video_mime(head) {
        if m.starts_with("audio/") {
            "audio"
        } else {
            "video"
        }
    } else if crate::notes::audio_mime(head).is_some() {
        "audio"
    } else {
        "other"
    }
}

/// Pick a file to link (Rust's dialog: the page never supplies a path).
#[tauri::command]
pub async fn link_file(
    app: tauri::AppHandle,
    files: tauri::State<'_, Files>,
) -> Result<Option<Linked>, String> {
    let Some(path) = app
        .dialog()
        .file()
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    files.0.lock().unwrap().register(&path).map(Some)
}

/// Whether this device has the linked file (and it's small enough to show inline).
#[tauri::command]
pub fn file_status(
    files: tauri::State<'_, Files>,
    fid: String,
    rel: Option<String>,
    size: u64,
) -> &'static str {
    match files.0.lock().unwrap().resolve(&fid, rel.as_deref(), size) {
        None => "missing",
        Some(_) if size > MAX_INLINE => "large",
        Some(_) => "ok",
    }
}

/// The bytes of a linked file this device has.
#[tauri::command]
pub fn read_file(
    files: tauri::State<'_, Files>,
    fid: String,
    rel: Option<String>,
    size: u64,
) -> Result<Response, String> {
    if size > MAX_INLINE {
        return Err("too large to show here".into());
    }
    let path = files
        .0
        .lock()
        .unwrap()
        .resolve(&fid, rel.as_deref(), size)
        .ok_or("not on this device")?;
    fs::read(path).map(Response::new).map_err(|e| e.to_string())
}

/// Open a linked file in its default app.
#[tauri::command]
pub fn open_file(
    app: tauri::AppHandle,
    files: tauri::State<'_, Files>,
    fid: String,
    rel: Option<String>,
    size: u64,
) -> Result<(), String> {
    let path = files
        .0
        .lock()
        .unwrap()
        .resolve(&fid, rel.as_deref(), size)
        .ok_or("not on this device")?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Find a missing linked file on this device (the user picks it; size must match).
#[tauri::command]
pub async fn locate_file(
    app: tauri::AppHandle,
    files: tauri::State<'_, Files>,
    fid: String,
    size: u64,
) -> Result<bool, String> {
    let Some(path) = app
        .dialog()
        .file()
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(false);
    };
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() != size {
        return Err("that file has a different size than the linked one".into());
    }
    let mut inner = files.0.lock().unwrap();
    inner.paths.insert(fid, path);
    inner.save()?;
    Ok(true)
}

/// The media folder: where files that should resolve on every device live.
#[tauri::command]
pub fn media_folder(files: tauri::State<'_, Files>) -> String {
    files.0.lock().unwrap().media.display().to_string()
}

/// Choose the media folder (Rust's folder dialog).
#[tauri::command]
pub async fn choose_media_folder(
    app: tauri::AppHandle,
    files: tauri::State<'_, Files>,
) -> Result<String, String> {
    // Pick first, then lock: other file commands keep working while the dialog is open.
    // Mobile has no folder picker (and 1.0 links local files on desktop only).
    #[cfg(desktop)]
    let picked = app
        .dialog()
        .file()
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok());
    #[cfg(mobile)]
    let picked: Option<PathBuf> = {
        let _ = app;
        None
    };
    let mut inner = files.0.lock().unwrap();
    if let Some(dir) = picked {
        inner.media = dir;
        inner.save()?;
    }
    Ok(inner.media.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_inside_the_media_folder_only() {
        let media = Path::new("/home/a/Mara media");
        assert_eq!(
            relative(media, Path::new("/home/a/Mara media/trip/v.mp4")).as_deref(),
            Some("trip/v.mp4")
        );
        assert_eq!(relative(media, Path::new("/home/a/Videos/v.mp4")), None);
        assert_eq!(relative(media, media), None);
    }

    #[test]
    fn under_refuses_escapes() {
        let media = Path::new("/m");
        assert_eq!(under(media, "a/b.mp4"), Some(PathBuf::from("/m/a/b.mp4")));
        for bad in ["../x", "a/../../x", "/etc/passwd", "a//b", "C:\\x", ""] {
            assert_eq!(under(media, bad), None, "{bad}");
        }
    }

    #[test]
    fn list_survives_reopen_and_resolves_by_size() {
        let dir = std::env::temp_dir().join(format!("mara-files-{}", std::process::id()));
        let media = dir.join("media");
        fs::create_dir_all(media.join("sub")).unwrap();
        let clip = media.join("sub/clip.bin");
        fs::write(&clip, b"12345").unwrap();
        let files = Files::open(&dir, &dir);
        let linked = {
            let mut inner = files.0.lock().unwrap();
            inner.media = media.clone();
            inner.register(&clip).unwrap()
        };
        assert_eq!(linked.rel.as_deref(), Some("sub/clip.bin"));
        assert_eq!(linked.size, 5);
        // Another "device": same media folder layout, no list entry for this fid.
        let other = Files::open(&dir.join("other"), &dir);
        other.0.lock().unwrap().media = media.clone();
        assert_eq!(
            other
                .0
                .lock()
                .unwrap()
                .resolve("unknown-fid", Some("sub/clip.bin"), 5),
            Some(clip.clone())
        );
        assert_eq!(
            other
                .0
                .lock()
                .unwrap()
                .resolve("x", Some("sub/clip.bin"), 6),
            None,
            "size differs"
        );
        // Reopen: the list and media folder come back.
        let again = Files::open(&dir, &dir);
        assert_eq!(again.0.lock().unwrap().media, media);
        assert_eq!(
            again.0.lock().unwrap().resolve(&linked.fid, None, 5),
            Some(clip)
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
