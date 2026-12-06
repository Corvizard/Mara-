//! Export a note as a PNG or a Markdown file (plan 0019). The page makes the file's bytes;
//! Rust asks where to save them (the system save dialog) and writes them. The page never
//! names a path, only a suggested file name. On Android the dialog returns a `content://`
//! address, which `tauri-plugin-fs` opens through the system.

use tauri::ipc::{InvokeBody, Request};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FsExt, OpenOptions};

use std::io::Write;

/// Ask where to save the request's body, suggesting the name in the `x-name` header
/// (percent-encoded: headers are ASCII). Returns the saved file's name, or `None` if the
/// user cancelled.
#[tauri::command]
pub async fn export_save(
    app: tauri::AppHandle,
    request: Request<'_>,
) -> Result<Option<String>, String> {
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .map(|n| file_name(&n))
        .ok_or("missing file name")?;
    let data = match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        // Android's IPC sends bytes as a JSON array (knowledge: tauri-2-apps.md).
        InvokeBody::Json(v) => {
            serde::Deserialize::deserialize(v).map_err(|e| format!("expected bytes: {e}"))?
        }
    };
    let (label, ext) = if name.ends_with(".png") {
        ("PNG image", "png")
    } else {
        ("Markdown", "md")
    };
    let Some(path) = app
        .dialog()
        .file()
        .set_file_name(&name)
        .add_filter(label, &[ext])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let shown = path
        .as_path()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(name);
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    let mut file = app
        .fs()
        .open(path, opts)
        .map_err(|e| format!("couldn't save: {e}"))?;
    file.write_all(&data)
        .and_then(|_| file.flush())
        .map_err(|e| format!("couldn't save: {e}"))?;
    Ok(Some(shown))
}

/// Decode `%XX` escapes (from the page's `encodeURIComponent`); bad escapes stay as typed.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A safe suggested file name: no folders, no control or reserved characters (Windows),
/// never empty.
fn file_name(s: &str) -> String {
    let clean: String = s
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.').to_string();
    if clean.is_empty() {
        "note".into()
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("Caf%C3%A9%20notes.md"), "Café notes.md");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("a%zzb%4"), "a%zzb%4");
    }

    #[test]
    fn file_names_have_no_folders_or_reserved_characters() {
        assert_eq!(file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_name("a:b*c?.png"), "a_b_c_.png");
        assert_eq!(file_name("  "), "note");
        assert_eq!(file_name("Plan.md"), "Plan.md");
    }
}
