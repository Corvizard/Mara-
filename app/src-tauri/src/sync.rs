//! Sync for the `mara-sync` build only (plan 0005; never compiled into `mara`, ADR 0007).
//!
//! A background thread runs the engine at the chosen interval (15 s unless the user picked
//! another, plan 0028), soon after local edits, and when asked (app focus, "Sync now"). In
//! manual-only mode only "Sync now" runs it. The open note goes through the app's state, since the app
//! owns its file while it's open; other notes are read and written directly.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mara_core::{BlobId, NoteStore, container};
use mara_sync::client::{self, Client};
use mara_sync::codec::Codec;
use mara_sync::engine::{Appended, Delta, DirLocal, Engine, Local, read_delta_at};
use mara_sync::keys::{self, AuthKey, MasterKey};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::notes;

/// Sync interval when the user chose none; also how often a waiting sign-up is looked at.
const INTERVAL: Duration = Duration::from_secs(15);
/// Shortest and longest interval the user may choose (plan 0028). Shorter only costs battery
/// and server load: edits already go out after EDIT_DELAY.
const MIN_AUTO: u64 = 15;
const MAX_AUTO: u64 = 24 * 3600;
/// How often a sign-up waiting for approval is checked while the app runs (plan 0024).
const REQUEST_INTERVAL: Duration = Duration::from_secs(60);
/// After a local edit, wait this long for more before syncing.
const EDIT_DELAY: Duration = Duration::from_secs(2);
/// "Sync now" and window focus start a server pass at most this often (user, 2026-12-14):
/// a press sooner waits for the rest, so repeated presses or focus changes become one pass.
/// Only spares the server what the app itself would send; the server must still limit
/// what any client sends.
const MANUAL_GAP: Duration = Duration::from_secs(15);

/// Saved account: the derived login key, never the password.
#[derive(Serialize, Deserialize, Clone)]
struct Account {
    url: String,
    user: String,
    auth: String,
    /// Encrypted accounts: the master key (plan 0006). Kept on the device because the
    /// notes here are plaintext anyway; never sent to the server unwrapped.
    #[serde(default)]
    master: Option<String>,
    /// The device secret the server gave at the last login (plan 0027).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<String>,
}

impl Account {
    fn master_key(&self) -> Result<Option<MasterKey>, ()> {
        match &self.master {
            None => Ok(None),
            Some(hex) => keys::from_hex(hex)
                .and_then(|k| k.try_into().ok())
                .map(|k| Some(MasterKey(k)))
                .ok_or(()),
        }
    }
}

#[derive(Serialize, Clone, Default)]
pub struct Status {
    configured: bool,
    url: String,
    user: String,
    encrypted: bool,
    /// Unix seconds of the last successful pass.
    last_sync: Option<u64>,
    last_error: Option<String>,
    syncing: bool,
    /// Not connected, but a sign-up to `url` as `user` waits for the owner's approval.
    waiting: bool,
}

struct Shared {
    dir: PathBuf,
    status: Mutex<Status>,
    /// (wake requested, earliest time to run).
    wake: Mutex<(bool, Option<Instant>)>,
    cv: Condvar,
    /// Ask for the local-network permission on the next pass (at start and on "Sync now").
    ask_network: AtomicBool,
    /// Check a waiting sign-up on the next pass, whenever it was last checked.
    check_request: AtomicBool,
    /// When the last server pass started (for MANUAL_GAP).
    last_pass: Mutex<Option<Instant>>,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// Held while any sync writes notes: server passes and nearby exchanges never touch the
/// same file at once (plan 0020).
pub(crate) static NOTES_LOCK: Mutex<()> = Mutex::new(());

/// Auto sync every this many seconds, or 0 for manual only (plan 0028).
static AUTO_SECS: AtomicU64 = AtomicU64::new(INTERVAL.as_secs());

/// How often to sync on the timer (server and nearby); `None`: manual only.
pub fn auto_interval() -> Option<Duration> {
    match AUTO_SECS.load(Ordering::Relaxed) {
        0 => None,
        s => Some(Duration::from_secs(s)),
    }
}

/// A chosen interval within the allowed range; 0 (manual only) stays 0.
fn clamp_auto(secs: u64) -> u64 {
    if secs == 0 {
        0
    } else {
        secs.clamp(MIN_AUTO, MAX_AUTO)
    }
}

/// This device's sync settings (`sync/settings.json`; plan 0028).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    /// Seconds between passes; 0 = manual only.
    #[serde(default = "default_interval")]
    interval: u64,
}

fn default_interval() -> u64 {
    INTERVAL.as_secs()
}

fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

fn load_settings(dir: &Path) -> Settings {
    let mut s: Settings = std::fs::read(settings_path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Settings {
            interval: default_interval(),
        });
    s.interval = clamp_auto(s.interval);
    s
}

#[tauri::command]
pub fn sync_settings() -> Settings {
    Settings {
        interval: AUTO_SECS.load(Ordering::Relaxed),
    }
}

/// Sync every `seconds` (clamped), or 0 for manual only. Takes effect at once; no pass is
/// forced.
#[tauri::command]
pub fn sync_set_interval(seconds: u64) -> Result<Settings, String> {
    let s = shared()?;
    let settings = Settings {
        interval: clamp_auto(seconds),
    };
    std::fs::create_dir_all(&s.dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(settings_path(&s.dir), json).map_err(|e| e.to_string())?;
    AUTO_SECS.store(settings.interval, Ordering::Relaxed);
    // Both loops measure their wait again.
    {
        let _w = s.wake.lock().unwrap();
        s.cv.notify_one();
    }
    crate::nearby::recheck();
    Ok(settings)
}

/// Called by `notes.rs` after a local edit: sync soon (server and nearby devices). Not in
/// manual-only mode: nothing leaves the device until "Sync now".
pub fn nudge() {
    if auto_interval().is_none() {
        return;
    }
    crate::nearby::nudge();
    if let Some(s) = SHARED.get() {
        let mut w = s.wake.lock().unwrap();
        w.0 = true;
        w.1.get_or_insert(Instant::now() + EDIT_DELAY);
        s.cv.notify_one();
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn account_path(dir: &Path) -> PathBuf {
    dir.join("account.json")
}

fn load_account(dir: &Path) -> Option<Account> {
    serde_json::from_slice(&std::fs::read(account_path(dir)).ok()?).ok()
}

/// Write the account file readable by the user only (it can log in as them).
fn save_account(dir: &Path, account: &Account) -> Result<(), String> {
    save_private(dir, &account_path(dir), account)
}

/// Keep the device secret the server just gave (plan 0027), unless the account was changed
/// meanwhile (connected again, new password): then the next sync's login brings its own.
fn save_device(dir: &Path, used: &Account, device: &str) {
    let Some(mut now) = load_account(dir) else {
        return;
    };
    if (&now.url, &now.user, &now.auth) != (&used.url, &used.user, &used.auth) {
        return;
    }
    now.device = Some(device.to_owned());
    if let Err(e) = save_account(dir, &now) {
        eprintln!("mara-sync: couldn't save the device secret: {e}");
    }
}

/// Write `value` as JSON to `path` (in `dir`), readable by the user only.
fn save_private(dir: &Path, path: &Path, value: &impl Serialize) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    // Created owner-only, so the keys are never readable by others, not even briefly
    // (plan 0021 review R7); then made owner-only in case the file was older.
    let mut f = std::fs::OpenOptions::new();
    f.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut f, 0o600);
    std::io::Write::write_all(&mut f.open(path).map_err(|e| e.to_string())?, &json)
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A sign-up waiting for the server owner's approval (plan 0024): the keys derived from the
/// password at sign-up, never the password. The same kind of secret as `account.json`
/// (which keeps `auth` and the master key), kept the same way.
#[derive(Serialize, Deserialize)]
struct Request {
    url: String,
    user: String,
    auth: String,
    kek: String,
    encrypt: bool,
}

impl Request {
    fn keys(&self) -> Option<keys::Derived> {
        Some(keys::Derived {
            auth: AuthKey(keys::from_hex(&self.auth)?.try_into().ok()?),
            kek: keys::from_hex(&self.kek)?.try_into().ok()?,
        })
    }
}

fn request_path(dir: &Path) -> PathBuf {
    dir.join("request.json")
}

fn load_request(dir: &Path) -> Option<Request> {
    serde_json::from_slice(&std::fs::read(request_path(dir)).ok()?).ok()
}

/// Per-account engine state, so switching servers never mixes up what was synced.
fn state_path(dir: &Path, account: &Account) -> PathBuf {
    let tag =
        keys::to_hex(&sha2_digest(format!("{}\n{}", account.url, account.user).as_bytes())[..8]);
    dir.join(format!("state-{tag}.json"))
}

fn sha2_digest(data: &[u8]) -> [u8; 32] {
    // mara-core's blob IDs are SHA-256; reuse that rather than another hash.
    BlobId::of(data).0
}

/// Start the sync thread (once, at app start).
pub fn start(app: &AppHandle, sync_dir: PathBuf, notes_dir: PathBuf) {
    // Before nearby::start, which reads the interval too.
    AUTO_SECS.store(load_settings(&sync_dir).interval, Ordering::Relaxed);
    crate::sync_log::init(&sync_dir);
    let account = load_account(&sync_dir);
    let request = account.is_none().then(|| load_request(&sync_dir)).flatten();
    let status = match (&account, &request) {
        (None, Some(r)) => Status {
            url: r.url.clone(),
            user: r.user.clone(),
            waiting: true,
            ..Default::default()
        },
        _ => Status {
            configured: account.is_some(),
            url: account.as_ref().map(|a| a.url.clone()).unwrap_or_default(),
            user: account.as_ref().map(|a| a.user.clone()).unwrap_or_default(),
            encrypted: account.as_ref().is_some_and(|a| a.master.is_some()),
            ..Default::default()
        },
    };
    let shared = Arc::new(Shared {
        dir: sync_dir,
        status: Mutex::new(status),
        // The first pass waits for the window: it calls `sync_now` once its listeners are
        // up (`panel.ts` initSync), else changes pulled before that are never shown.
        // INTERVAL is the fallback.
        wake: Mutex::new((false, None)),
        cv: Condvar::new(),
        ask_network: AtomicBool::new(true),
        check_request: AtomicBool::new(true),
        last_pass: Mutex::new(None),
    });
    let _ = SHARED.set(shared.clone());
    let app = app.clone();
    std::thread::spawn(move || run(app, shared, notes_dir));
}

fn run(app: AppHandle, shared: Arc<Shared>, notes_dir: PathBuf) {
    let mut engine: Option<(String, Engine<AppLocal>)> = None;
    let mut request_checked: Option<Instant> = None;
    loop {
        // Wait for a nudge or the interval (read again when the setting changes; none in
        // manual-only mode), then honour any "not before" delay.
        {
            // A sign-up waiting for approval is looked at on the default timer, whatever
            // the setting: it isn't a sync.
            let configured = shared.status.lock().unwrap().configured;
            let since = Instant::now();
            let mut w = shared.wake.lock().unwrap();
            while !w.0 {
                match if configured {
                    auto_interval()
                } else {
                    Some(INTERVAL)
                } {
                    None => w = shared.cv.wait(w).unwrap(),
                    Some(every) => {
                        let left = every.saturating_sub(since.elapsed());
                        if left.is_zero() {
                            break;
                        }
                        w = shared.cv.wait_timeout(w, left).unwrap().0;
                    }
                }
            }
            while let Some(at) = w.1 {
                let left = at.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                w = shared.cv.wait_timeout(w, left).unwrap().0;
            }
            *w = (false, None);
        }
        let Some(account) = load_account(&shared.dir) else {
            engine = None;
            let due = request_checked.is_none_or(|t| t.elapsed() >= REQUEST_INTERVAL);
            if shared.check_request.swap(false, Ordering::Relaxed) || due {
                request_checked = Some(Instant::now());
                check_request(&app, &shared);
            }
            continue;
        };
        let key = format!(
            "{}\n{}\n{}\n{:?}",
            account.url, account.user, account.auth, account.master
        );
        if engine.as_ref().is_none_or(|(k, _)| *k != key) {
            let Some(auth) = keys::from_hex(&account.auth)
                .and_then(|a| a.try_into().ok())
                .map(AuthKey)
            else {
                set_error(&shared, "saved account is damaged; connect again");
                continue;
            };
            let Ok(master) = account.master_key() else {
                set_error(&shared, "saved account is damaged; connect again");
                continue;
            };
            let codec = master.as_ref().map_or(Codec::Plain, Codec::encrypted);
            let local = match NoteStore::open(&notes_dir) {
                Ok(store) => AppLocal {
                    app: app.clone(),
                    dir: DirLocal { store },
                },
                Err(e) => {
                    set_error(&shared, &e.to_string());
                    continue;
                }
            };
            let client =
                Client::new(&account.url, &account.user, auth).with_device(account.device.clone());
            engine = Some((
                key,
                Engine::new(client, local, state_path(&shared.dir, &account), codec),
            ));
        }
        // Android 17: a server on the home network needs the user's OK (plan 0020).
        if is_local_server(&account.url)
            && !tauri_plugin_mara_nearby::local_network(
                &app,
                shared.ask_network.swap(false, Ordering::Relaxed),
            )
        {
            set_error(&shared, LOCAL_DENIED);
            let _ = app.emit("mara-sync-status", ());
            continue;
        }
        let (_, eng) = engine.as_mut().unwrap();
        *shared.last_pass.lock().unwrap() = Some(Instant::now());
        shared.status.lock().unwrap().syncing = true;
        let _ = app.emit("mara-sync-status", ());
        let result = {
            let _notes = NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            eng.sync_once()
        };
        if let Some(d) = eng.client.device()
            && account.device.as_deref() != Some(d)
        {
            save_device(&shared.dir, &account, d);
        }
        match &result {
            Ok(r) => crate::sync_log::record(now_secs(), crate::sync_log::SERVER, Ok(r)),
            Err(e) => {
                crate::sync_log::record(now_secs(), crate::sync_log::SERVER, Err(&e.to_string()))
            }
        }
        {
            let mut st = shared.status.lock().unwrap();
            st.syncing = false;
            match &result {
                Ok(_) => {
                    st.last_sync = Some(now_secs());
                    st.last_error = None;
                }
                Err(e) => st.last_error = Some(e.to_string()),
            }
        }
        if let Ok(report) = &result
            && (!report.created.is_empty()
                || !report.deleted.is_empty()
                || !report.changed.is_empty())
        {
            let _ = app.emit("mara-notes-changed", ());
        }
        let _ = app.emit("mara-sync-status", ());
    }
}

pub(crate) const LOCAL_DENIED: &str = "Mara Sync isn't allowed on your home network. Allow \"Nearby devices\" when asked, or in Android's settings (Apps, Mara Sync, Permissions), then try again.";

/// Whether the server is on this network (a private, link-local or `.local` address), where
/// Android 17 asks the user first. This machine (loopback) is always allowed.
fn is_local_server(url: &str) -> bool {
    let host = host_of(url);
    if host.ends_with(".local") {
        return true;
    }
    let local = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        return local(ip);
    }
    // A name: local if it resolves to a local address (a home server's own name).
    (host, 0)
        .to_socket_addrs()
        .is_ok_and(|mut a| a.any(|a| local(a.ip())))
}

/// Before connecting to `url`: on Android 17, ask for the local network if it's there.
fn allow_network(app: &AppHandle, url: &str) -> Result<(), String> {
    if is_local_server(url) && !tauri_plugin_mara_nearby::local_network(app, true) {
        return Err(LOCAL_DENIED.into());
    }
    Ok(())
}

/// Save a sign-up that waits for approval and show it as waiting (plan 0024).
fn remember_request(
    s: &Shared,
    url: String,
    user: String,
    derived: &keys::Derived,
    encrypt: bool,
) -> Result<(), String> {
    let request = Request {
        url: url.clone(),
        user: user.clone(),
        auth: keys::to_hex(&derived.auth.0),
        kek: keys::to_hex(&derived.kek),
        encrypt,
    };
    save_private(&s.dir, &request_path(&s.dir), &request)?;
    *s.status.lock().unwrap() = Status {
        url,
        user,
        waiting: true,
        ..Default::default()
    };
    Ok(())
}

/// Try a waiting sign-up once (plan 0024): connect if the owner approved it, drop it if they
/// declined (the account is gone), keep waiting otherwise.
fn check_request(app: &AppHandle, shared: &Shared) {
    let Some(request) = load_request(&shared.dir) else {
        return;
    };
    // A home-network server on Android 17 needs the permission; don't ask from here.
    if is_local_server(&request.url) && !tauri_plugin_mara_nearby::local_network(app, false) {
        return;
    }
    let Some(derived) = request.keys() else {
        let _ = std::fs::remove_file(request_path(&shared.dir));
        *shared.status.lock().unwrap() = Status::default();
        let _ = app.emit("mara-sync-status", ());
        return;
    };
    match client::connect_with(&request.url, &request.user, derived, request.encrypt) {
        Ok(session) => {
            if let Err(e) = use_session(shared, request.url, request.user, &session) {
                set_error(shared, &e);
            }
        }
        Err(client::Error::Unauthorized) => {
            let _ = std::fs::remove_file(request_path(&shared.dir));
            *shared.status.lock().unwrap() = Status {
                last_error: Some(format!(
                    "The server's owner declined the account {} (or removed it).",
                    request.user
                )),
                ..Default::default()
            };
        }
        Err(client::Error::Refused(m)) if m == client::PENDING => {
            shared.status.lock().unwrap().last_error = None;
        }
        Err(e) => set_error(shared, &format!("Couldn't check: {e}")),
    }
    let _ = app.emit("mara-sync-status", ());
}

fn set_error(shared: &Shared, msg: &str) {
    shared.status.lock().unwrap().last_error = Some(msg.to_owned());
}

/// Edits from another device for the open note, for the UI to apply.
#[derive(Serialize, Clone)]
struct RemoteUpdate {
    note: String,
    updates: Vec<Vec<u8>>,
}

/// [`Local`] for the app: the open note goes through the app's state (and the UI);
/// everything else to disk.
pub(crate) struct AppLocal {
    pub(crate) app: AppHandle,
    pub(crate) dir: DirLocal,
}

impl AppLocal {
    fn state(&self) -> tauri::State<'_, notes::State> {
        self.app.state::<notes::State>()
    }
}

impl Local for AppLocal {
    fn ids(&self) -> Result<Vec<String>, String> {
        self.dir.ids()
    }

    fn read_delta(&self, id: &str, from: u64) -> Result<Delta, String> {
        read_delta_at(
            &self
                .dir
                .store
                .path(&mara_core::NoteId::parse(id).map_err(|e| e.to_string())?),
            from,
        )
    }

    fn append_remote(&self, id: &str, updates: &[Vec<u8>]) -> Result<Appended, String> {
        let open = self.state().with_open(id, |note, file| {
            let (before, after) = file
                .append_remote(note, updates)
                .map_err(|e| e.to_string())?;
            if after > before
                && let Ok(nid) = mara_core::NoteId::parse(id)
            {
                // A synced edit is an edit: the note list sorts by it (ADR 0014).
                let _ = self.dir.store.mark_edited(&nid, note);
            }
            let generation = container::read(file.path())
                .map_err(|e| e.to_string())?
                .generation;
            Ok::<_, String>(Appended {
                before,
                after,
                generation,
            })
        });
        match open {
            Some(result) => {
                let appended = result?;
                let msg = RemoteUpdate {
                    note: id.to_owned(),
                    updates: updates.to_vec(),
                };
                let _ = self.app.emit("mara-remote-update", msg);
                Ok(appended)
            }
            None => self.dir.append_remote(id, updates),
        }
    }

    fn missing_blobs(&self, id: &str) -> Result<Vec<BlobId>, String> {
        match self
            .state()
            .with_open(id, |note, file| file.missing_blobs(note))
        {
            Some(missing) => Ok(missing),
            None => self.dir.missing_blobs(id),
        }
    }

    fn blob(&self, id: &str, blob: &BlobId) -> Result<Vec<u8>, String> {
        match self
            .state()
            .with_open(id, |_, file| file.blob(blob).map_err(|e| e.to_string()))
        {
            Some(r) => r,
            None => self.dir.blob(id, blob),
        }
    }

    fn put_blob(&self, id: &str, data: &[u8]) -> Result<BlobId, String> {
        match self
            .state()
            .with_open(id, |_, file| file.put_blob(data).map_err(|e| e.to_string()))
        {
            Some(r) => r,
            None => self.dir.put_blob(id, data),
        }
    }

    fn delete(&self, id: &str) -> Result<(), String> {
        if self.state().close_if_open(id) {
            let _ = self.app.emit("mara-note-deleted", id.to_owned());
        }
        self.dir.delete(id)
    }

    fn snapshot(&self, id: &str) -> Result<Vec<u8>, String> {
        // The open note's memory state can be ahead of its file.
        match self.state().with_open(id, |note, _| note.to_bytes()) {
            Some(state) => Ok(state),
            None => self.dir.snapshot(id),
        }
    }

    fn token(&self, id: &str) -> Result<String, String> {
        // The open note's file changes as autosave writes it; the token follows the file.
        self.dir.token(id)
    }
}

fn shared() -> Result<&'static Arc<Shared>, String> {
    SHARED.get().ok_or_else(|| "sync is not running".to_owned())
}

#[tauri::command]
pub fn sync_status() -> Result<Status, String> {
    Ok(shared()?.status.lock().unwrap().clone())
}

/// Log in (deriving the key is slow on purpose) and save the account.
#[tauri::command(async)]
pub fn sync_connect(
    app: AppHandle,
    url: String,
    user: String,
    password: String,
    encrypt: bool,
) -> Result<Status, String> {
    let s = shared()?;
    let url = check_url(&url)?;
    allow_network(&app, &url)?;
    let user = user.trim().to_lowercase();
    // Logs in and settles the account's mode: an encrypted account stays encrypted; only
    // the first device on an empty account chooses (plan 0006).
    let derived = client::derive_keys(&url, &user, &password).map_err(|e| e.to_string())?;
    let kept = keys::Derived {
        auth: derived.auth.clone(),
        kek: derived.kek,
    };
    match client::connect_with(&url, &user, derived, encrypt) {
        Ok(session) => use_session(s, url, user, &session),
        // An account that still waits for approval: remember it like a sign-up (plan 0024).
        Err(client::Error::Refused(m)) if m == client::PENDING => {
            remember_request(s, url, user, &kept, encrypt)?;
            Err(m)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// How a server takes new accounts, for the sign-up form (plan 0021). None when the
/// server is too old to create accounts from the app.
#[tauri::command(async)]
pub fn sync_signup_mode(app: AppHandle, url: String) -> Result<Option<client::SignupMode>, String> {
    let url = check_url(&url)?;
    allow_network(&app, &url)?;
    client::signup_mode(&url).map_err(|e| e.to_string())
}

/// What a sign-up step left to do; on "active" the app is connected and `status` set.
#[derive(Serialize)]
pub struct SignUpResult {
    /// "active", "pending" (waits for the owner's approval) or "verify" (emailed code).
    state: &'static str,
    status: Option<Status>,
}

/// Connect once the account is active; otherwise say what it waits for.
fn after_sign_up(
    s: &Shared,
    signed: client::Signed,
    url: String,
    user: String,
    password: &str,
    encrypt: bool,
    derived: Option<keys::Derived>,
) -> Result<SignUpResult, String> {
    let state = match signed {
        client::Signed::Pending => {
            // Remember the request (keys, not the password), so the app finishes it once
            // the owner approves, even after a restart (plan 0024).
            let derived = match derived {
                Some(d) => d,
                None => client::derive_keys(&url, &user, password).map_err(|e| e.to_string())?,
            };
            remember_request(s, url, user, &derived, encrypt)?;
            return Ok(SignUpResult {
                state: "pending",
                status: Some(s.status.lock().unwrap().clone()),
            });
        }
        client::Signed::Verify => "verify",
        client::Signed::Active => {
            let session =
                client::connect(&url, &user, password, encrypt).map_err(|e| e.to_string())?;
            let status = use_session(s, url, user, &session)?;
            return Ok(SignUpResult {
                state: "active",
                status: Some(status),
            });
        }
    };
    Ok(SignUpResult {
        state,
        status: None,
    })
}

/// Create an account (plan 0021): with the code the server's owner gave (ADR 0023), or
/// without one where the server takes sign-ups, then connect if it's active at once. Only
/// a fresh salt and the key derived from `password` reach the server.
#[tauri::command(async)]
pub fn sync_sign_up(
    app: AppHandle,
    url: String,
    user: String,
    code: Option<String>,
    email: Option<String>,
    password: String,
    encrypt: bool,
) -> Result<SignUpResult, String> {
    let s = shared()?;
    let url = check_url(&url)?;
    allow_network(&app, &url)?;
    let user = user.trim().to_lowercase();
    let code = code.as_deref().map(str::trim).filter(|c| !c.is_empty());
    let email = email.as_deref().map(str::trim).filter(|e| !e.is_empty());
    let (signed, derived) = client::sign_up_keeping_keys(&url, &user, &password, code, email)
        .map_err(|e| e.to_string())?;
    after_sign_up(s, signed, url, user, &password, encrypt, Some(derived))
}

/// Finish a sign-up with the emailed code, then connect if the account is active.
#[tauri::command(async)]
pub fn sync_verify_email(
    app: AppHandle,
    url: String,
    user: String,
    password: String,
    code: String,
    encrypt: bool,
) -> Result<SignUpResult, String> {
    let s = shared()?;
    let url = check_url(&url)?;
    allow_network(&app, &url)?;
    let user = user.trim().to_lowercase();
    let signed =
        client::verify_email(&url, &user, &password, code.trim()).map_err(|e| e.to_string())?;
    after_sign_up(s, signed, url, user, &password, encrypt, None)
}

/// Email a new sign-up code.
#[tauri::command(async)]
pub fn sync_new_email_code(
    app: AppHandle,
    url: String,
    user: String,
    password: String,
) -> Result<(), String> {
    let url = check_url(&url)?;
    allow_network(&app, &url)?;
    client::new_code(&url, user.trim().to_lowercase().as_str(), &password)
        .map_err(|e| e.to_string())
}

fn check_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/').to_owned();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("the server address must start with http:// or https://".into());
    }
    if url.starts_with("http://") && !private_path(&url) {
        return Err(
            "use https:// for a server on the internet: http:// would send your \
                    login, and the notes of an unencrypted account, unprotected. http:// \
                    works for this computer, your home network and private tunnels."
                .into(),
        );
    }
    Ok(url)
}

/// The URL's host (no brackets, port or user info).
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    }
}

/// Whether plain http:// to this server stays off the open internet (plan 0021 review
/// R3): this computer, the home network (private, link-local, `.local`, `.lan`,
/// `.home.arpa`), or a private tunnel that encrypts by itself (Tailscale: 100.64.0.0/10,
/// `.ts.net`). A name must resolve only to such addresses.
fn private_path(url: &str) -> bool {
    let host = host_of(url).to_ascii_lowercase();
    if host == "localhost"
        || [".local", ".lan", ".home.arpa", ".ts.net"]
            .iter()
            .any(|s| host.ends_with(s))
    {
        return true;
    }
    let ok = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        return ok(ip);
    }
    (host.as_str(), 0).to_socket_addrs().is_ok_and(|a| {
        let all: Vec<_> = a.collect();
        !all.is_empty() && all.iter().all(|a| ok(a.ip()))
    })
}

/// Save a logged-in account on this device and sync with it.
fn use_session(
    s: &Shared,
    url: String,
    user: String,
    session: &client::Session,
) -> Result<Status, String> {
    let encrypted = session.master.is_some();
    // Connected: any waiting sign-up on this device is settled or replaced.
    let _ = std::fs::remove_file(request_path(&s.dir));
    save_account(
        &s.dir,
        &Account {
            url: url.clone(),
            user: user.clone(),
            auth: keys::to_hex(&session.client.auth_key().0),
            master: session.master.as_ref().map(|m| keys::to_hex(&m.0)),
            device: session.client.device().map(str::to_owned),
        },
    )?;
    {
        let mut st = s.status.lock().unwrap();
        *st = Status {
            configured: true,
            url,
            user,
            encrypted,
            ..Default::default()
        };
    }
    wake_server();
    sync_status()
}

fn saved_account(s: &Shared) -> Result<(Account, Option<MasterKey>), String> {
    let account = load_account(&s.dir).ok_or("this device isn't connected")?;
    let master = account
        .master_key()
        .map_err(|_| "saved account is damaged; connect again")?;
    Ok((account, master))
}

/// Change the account's password (plan 0008). Other devices must then connect again
/// with the new one; notes are not re-encrypted.
#[tauri::command(async)]
pub fn sync_change_password(old_password: String, new_password: String) -> Result<(), String> {
    let s = shared()?;
    let (mut account, master) = saved_account(s)?;
    let auth = client::change_password(
        &account.url,
        &account.user,
        &old_password,
        &new_password,
        master.as_ref(),
    )
    .map_err(|e| match e {
        client::Error::Unauthorized => "the current password is wrong".to_owned(),
        e => e.to_string(),
    })?;
    account.auth = keys::to_hex(&auth.0);
    account.device = None; // the server forgot every device; the next login gets a new one
    save_account(&s.dir, &account)?;
    wake_server();
    Ok(())
}

/// Make a new recovery code for an encrypted account, replacing any earlier one. The
/// code is returned for the UI to show once; it is not stored on this device.
#[tauri::command(async)]
pub fn sync_new_recovery_code() -> Result<String, String> {
    let s = shared()?;
    let (account, master) = saved_account(s)?;
    let master = master.ok_or("only encrypted accounts have a recovery code")?;
    let auth = keys::from_hex(&account.auth)
        .and_then(|a| a.try_into().ok())
        .map(AuthKey)
        .ok_or("saved account is damaged; connect again")?;
    let code = Client::new(&account.url, &account.user, auth)
        .with_device(account.device.clone())
        .new_recovery_code(&master)
        .map_err(|e| e.to_string())?;
    Ok(code.display())
}

/// Forgot the password: set a new one with the recovery code and connect with it.
#[tauri::command(async)]
pub fn sync_recover(
    app: AppHandle,
    url: String,
    user: String,
    code: String,
    new_password: String,
) -> Result<Status, String> {
    let s = shared()?;
    let url = check_url(&url)?;
    allow_network(&app, &url)?;
    let user = user.trim().to_lowercase();
    let code = keys::RecoveryCode::parse(&code)
        .ok_or("that isn't a recovery code (32 letters and digits)")?;
    let session = client::recover(&url, &user, &code, &new_password).map_err(|e| e.to_string())?;
    use_session(s, url, user, &session)
}

/// Sync now. `ask` ("Sync now" pressed, not a focus change or start-up): also ask again for
/// the local network if Android needs it, and sync with nearby devices too. In manual-only
/// mode only the button counts. The server pass waits until MANUAL_GAP after the last one;
/// returns the seconds left when it has to wait.
#[tauri::command]
pub fn sync_now(ask: Option<bool>) -> Option<u64> {
    let pressed = ask == Some(true);
    if !pressed && auto_interval().is_none() {
        return None;
    }
    if pressed {
        crate::nearby::nudge();
    }
    let s = SHARED.get()?;
    if pressed {
        s.ask_network.store(true, Ordering::Relaxed);
    }
    let now = Instant::now();
    let at = not_before(*s.last_pass.lock().unwrap(), now);
    let mut w = s.wake.lock().unwrap();
    *w = (true, at);
    s.cv.notify_one();
    at.map(|t| t.saturating_duration_since(now).as_secs_f64().ceil() as u64)
}

/// When a requested pass may run, given when the last one started: None = now.
fn not_before(last: Option<Instant>, now: Instant) -> Option<Instant> {
    last.map(|t| t + MANUAL_GAP).filter(|&t| t > now)
}

/// Run a server pass now, whatever the setting (after connecting, a new password, ...).
fn wake_server() {
    if let Some(s) = SHARED.get() {
        let mut w = s.wake.lock().unwrap();
        *w = (true, None);
        s.cv.notify_one();
    }
}

/// Check a waiting sign-up now ("Check now"); the result arrives as a status change.
#[tauri::command]
pub fn sync_check_request() -> Result<(), String> {
    let s = shared()?;
    s.check_request.store(true, Ordering::Relaxed);
    wake_server();
    Ok(())
}

/// Stop waiting for a sign-up on this device. The request stays on the server for its
/// owner to decline; the password still works there if they approve it.
#[tauri::command]
pub fn sync_cancel_request() -> Result<Status, String> {
    let s = shared()?;
    let _ = std::fs::remove_file(request_path(&s.dir));
    *s.status.lock().unwrap() = Status::default();
    sync_status()
}

/// Forget the account on this device. Notes stay; they just stop syncing.
#[tauri::command]
pub fn sync_disconnect() -> Result<Status, String> {
    let s = shared()?;
    let _ = std::fs::remove_file(account_path(&s.dir));
    *s.status.lock().unwrap() = Status::default();
    sync_status()
}

#[cfg(test)]
mod tests {
    use super::{Request, check_url, is_local_server};

    #[test]
    fn a_saved_request_gives_back_its_keys_and_holds_no_password() {
        let derived = mara_sync::keys::derive("a long password here", &[3; 16]).unwrap();
        let r = Request {
            url: "https://example.com".into(),
            user: "ann".into(),
            auth: mara_sync::keys::to_hex(&derived.auth.0),
            kek: mara_sync::keys::to_hex(&derived.kek),
            encrypt: true,
        };
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains("a long password here"));
        let back: Request = serde_json::from_str(&json).unwrap();
        let keys = back.keys().unwrap();
        assert!(keys.auth == derived.auth && keys.kek == derived.kek);
        let damaged = Request {
            auth: "zz".into(),
            ..back
        };
        assert!(damaged.keys().is_none());
    }

    #[test]
    fn plain_http_only_off_the_open_internet() {
        for url in [
            "http://localhost:8787",
            "http://127.0.0.1:8787",
            "http://192.168.1.20:8787",
            "http://[fe80::1]:8787",
            "http://nas.local:8787",
            "http://100.101.102.103:8787",
            "http://box.tail1234.ts.net",
            "https://203.0.113.7",
            "https://notes.example.com",
        ] {
            assert!(check_url(url).is_ok(), "{url}");
        }
        for url in [
            "http://203.0.113.7:8443",
            "http://[2001:db8::1]/",
            "http://8.8.8.8",
        ] {
            assert!(check_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn home_network_servers_are_local() {
        for url in [
            "http://192.168.0.10:8787",
            "http://10.0.0.2",
            "https://172.20.1.1/x",
            "http://[fd12::1]:8787",
            "http://[fe80::1]",
            "http://nas.local:8787",
            "http://169.254.3.4",
        ] {
            assert!(is_local_server(url), "{url}");
        }
        for url in [
            "http://127.0.0.1:8787",
            "http://[::1]",
            "https://8.8.8.8",
            "https://172.32.0.1",
            "http://100.69.36.80",
        ] {
            assert!(!is_local_server(url), "{url}");
        }
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn requested_passes_keep_their_distance() {
        let now = Instant::now();
        assert_eq!(not_before(None, now), None, "first pass: at once");
        assert_eq!(
            not_before(Some(now - MANUAL_GAP), now),
            None,
            "gap over: at once"
        );
        let last = now - Duration::from_secs(5);
        assert_eq!(
            not_before(Some(last), now),
            Some(last + MANUAL_GAP),
            "10 s left"
        );
    }

    #[test]
    fn intervals_are_clamped_and_manual_stays_manual() {
        assert_eq!(clamp_auto(0), 0);
        assert_eq!(clamp_auto(1), MIN_AUTO);
        assert_eq!(clamp_auto(300), 300);
        assert_eq!(clamp_auto(u64::MAX), MAX_AUTO);
    }

    #[test]
    fn missing_or_damaged_settings_mean_the_default() {
        let dir = std::env::temp_dir().join(format!("mara-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_settings(&dir).interval, 15);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(settings_path(&dir), b"{}").unwrap();
        assert_eq!(load_settings(&dir).interval, 15);
        std::fs::write(settings_path(&dir), br#"{"interval":5}"#).unwrap();
        assert_eq!(load_settings(&dir).interval, MIN_AUTO);
        std::fs::write(settings_path(&dir), br#"{"interval":0}"#).unwrap();
        assert_eq!(load_settings(&dir).interval, 0);
    }
}
