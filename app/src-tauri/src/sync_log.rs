//! The sync log (plan 0028; mara-sync only): the latest passes, server and nearby, kept in
//! `sync/log.json` so a restart doesn't erase them. Recorded always, shown only when the
//! user turns it on ("⋯" menu). Holds counts, times, errors and nearby device names; never
//! note titles, contents or IDs.
//!
//! Passes that move nothing, or fail the same way again, fold into the newest entry from
//! the same source (`passes` counts them); otherwise a 15 s timer would push everything
//! useful out within minutes.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mara_sync::engine::Report;
use serde::{Deserialize, Serialize};

/// Entries kept, newest first.
pub const MAX: usize = 50;
/// Source name of server passes; nearby passes use the other device's name.
pub const SERVER: &str = "server";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Entry {
    /// Unix seconds of the latest pass this entry stands for.
    pub at: u64,
    /// Unix seconds of the first one (equal to `at` unless passes were folded in).
    pub since: u64,
    /// How many passes this entry stands for.
    pub passes: u32,
    /// [`SERVER`] or the nearby device's name.
    pub with: String,
    pub created: usize,
    pub changed: usize,
    pub deleted: usize,
    /// Edits (records) received and sent.
    pub received: usize,
    pub sent: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Entry {
    pub fn new(at: u64, with: &str, result: Result<&Report, &str>) -> Self {
        let mut e = Entry {
            at,
            since: at,
            passes: 1,
            with: with.to_owned(),
            ..Default::default()
        };
        match result {
            Ok(r) => {
                e.created = r.created.len();
                e.changed = r.changed.len();
                e.deleted = r.deleted.len();
                e.received = r.records_pulled;
                e.sent = r.records_pushed;
            }
            Err(msg) => e.error = Some(msg.to_owned()),
        }
        e
    }

    fn quiet(&self) -> bool {
        self.created + self.changed + self.deleted + self.received + self.sent == 0
    }

    /// Whether `next` says nothing new after `self`: nothing moved, same outcome.
    fn repeats(&self, next: &Entry) -> bool {
        self.with == next.with && self.quiet() && next.quiet() && self.error == next.error
    }
}

pub struct Log {
    path: PathBuf,
    entries: Vec<Entry>,
}

impl Log {
    /// The log at `path`; a missing or damaged file starts empty.
    pub fn open(path: &Path) -> Self {
        let mut entries: Vec<Entry> = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        entries.truncate(MAX);
        Log {
            path: path.to_owned(),
            entries,
        }
    }

    pub fn add(&mut self, entry: Entry) {
        let last = self.entries.iter().position(|e| e.with == entry.with);
        match last {
            Some(i) if self.entries[i].repeats(&entry) => {
                let mut e = self.entries.remove(i);
                e.at = entry.at;
                e.passes = e.passes.saturating_add(1);
                self.entries.insert(0, e);
            }
            _ => {
                self.entries.insert(0, entry);
                self.entries.truncate(MAX);
            }
        }
        self.save();
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// A failed write only costs the log.
    fn save(&self) {
        let Ok(json) = serde_json::to_vec(&self.entries) else {
            return;
        };
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// Open the log in the sync folder (once, at app start).
pub fn init(sync_dir: &Path) {
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Log::open(&sync_dir.join("log.json")));
}

/// Record one pass with `with` (see [`Entry::with`]).
pub fn record(at: u64, with: &str, result: Result<&Report, &str>) {
    if let Some(log) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        log.add(Entry::new(at, with, result));
    }
}

#[tauri::command]
pub fn sync_log() -> Vec<Entry> {
    LOG.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|l| l.entries().to_vec())
        .unwrap_or_default()
}

#[tauri::command]
pub fn sync_log_clear() {
    if let Some(log) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        log.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mara-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("log.json")
    }

    fn pulled(n: usize) -> Report {
        Report {
            created: vec!["a".into(); n],
            records_pulled: n,
            ..Default::default()
        }
    }

    #[test]
    fn keeps_the_newest_entries_and_survives_reopening() {
        let path = tmp("ring");
        let mut log = Log::open(&path);
        for i in 0..(MAX as u64 + 10) {
            log.add(Entry::new(i, SERVER, Ok(&pulled(1))));
        }
        assert_eq!(log.entries().len(), MAX);
        assert_eq!(log.entries()[0].at, MAX as u64 + 9);
        let again = Log::open(&path);
        assert_eq!(again.entries(), log.entries());
    }

    #[test]
    fn quiet_passes_and_repeated_errors_fold_per_source() {
        let mut log = Log::open(&tmp("fold"));
        log.add(Entry::new(1, SERVER, Ok(&pulled(2))));
        log.add(Entry::new(2, SERVER, Ok(&Report::default())));
        log.add(Entry::new(3, "Phone", Err("not reachable")));
        log.add(Entry::new(4, SERVER, Ok(&Report::default())));
        log.add(Entry::new(5, "Phone", Err("not reachable")));
        let e = log.entries();
        assert_eq!(e.len(), 3, "{e:?}");
        assert_eq!(
            (e[0].with.as_str(), e[0].passes, e[0].since, e[0].at),
            ("Phone", 2, 3, 5)
        );
        assert_eq!(
            (e[1].with.as_str(), e[1].passes, e[1].since, e[1].at),
            (SERVER, 2, 2, 4)
        );
        assert_eq!(e[2].created, 2, "a pass that moved notes is never folded");
        // A different error is news.
        log.add(Entry::new(6, "Phone", Err("refused")));
        assert_eq!(log.entries().len(), 4);
    }

    #[test]
    fn a_damaged_file_starts_empty_and_clear_empties() {
        let path = tmp("damaged");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{not json").unwrap();
        let mut log = Log::open(&path);
        assert!(log.entries().is_empty());
        log.add(Entry::new(1, SERVER, Ok(&pulled(1))));
        log.clear();
        assert!(Log::open(&path).entries().is_empty());
    }
}
