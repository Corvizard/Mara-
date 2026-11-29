//! Installed font families, for the text font picker (plan 0012). The webview can't list
//! them itself (the Local Font Access API is Chromium-only).

/// Family names of the fonts installed on this device, sorted, without duplicates.
/// Scanning reads every font file's name table, so it runs off the main thread.
#[tauri::command]
pub async fn list_fonts() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(scan)
        .await
        .unwrap_or_default()
}

fn scan() -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    // fontdb has no Android branch; the system fonts live here.
    #[cfg(target_os = "android")]
    db.load_fonts_dir("/system/fonts");
    let mut names: Vec<String> = db
        .faces()
        .filter_map(|f| f.families.first().map(|(name, _)| name.trim().to_string()))
        .filter(|n| !n.is_empty() && !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| (n.to_lowercase(), n.clone()));
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_sorted_unique_families() {
        let names = super::scan();
        let mut sorted = names.clone();
        sorted.sort_by_key(|n| (n.to_lowercase(), n.clone()));
        sorted.dedup();
        assert_eq!(names, sorted);
    }
}
