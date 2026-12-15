//! Nearby sync in the app (plan 0020 step 4; mara-sync only): paired devices on the same
//! network find each other and sync, with no server.
//!
//! - A listener answers other devices (pairing, or a sync with a member).
//! - mDNS announces this device (`_mara._tcp`, with its key, and `p=1` while it shows a
//!   pairing code) and finds the others. Addresses that worked are remembered, for networks
//!   that block multicast.
//! - A loop syncs with every member it can reach: soon after a local edit, when one turns
//!   up, and at the chosen interval (`sync::auto_interval`, plan 0028; in manual-only mode
//!   only on "Sync now", and devices that call this one are still answered). On the timer the device with the higher key waits while the other
//!   keeps calling it, so two devices don't keep calling each other at the same moment.
//! - Every exchange holds `sync::NOTES_LOCK`, like the server pass. An incoming exchange
//!   waits for it only briefly, then lets the other device retry, so two devices syncing
//!   with each other at once can't block each other.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use mara_core::NoteStore;
use mara_sync::engine::{DirLocal, Report};
use mara_sync::keys::{self, to_hex};
use mara_sync::peer::group::Key;
use mara_sync::peer::{Answered, Nearby};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::sync::{AppLocal, NOTES_LOCK};

const SERVICE: &str = "_mara._tcp.local.";
/// Preferred listening port, so remembered addresses stay valid across restarts; any free
/// port if it's taken.
pub const PORT: u16 = 8790;
/// The interval when manual-only mode leaves none, for "lately" below.
const INTERVAL: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How long an incoming exchange waits for the notes lock before giving up.
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// How long joining waits for a device showing a code to turn up on the network.
const FIND_WAIT: Duration = Duration::from_secs(4);
/// Addresses kept per device, and devices kept in all (mDNS announcements are untrusted).
const MAX_ADDRS: usize = 8;
const MAX_DEVICES_SEEN: usize = 256;

#[derive(Serialize, Clone, Default)]
pub struct Device {
    key: String,
    name: String,
    /// Reached in the last round.
    online: bool,
    last_sync: Option<u64>,
    error: Option<String>,
}

#[derive(Serialize, Clone, Default)]
pub struct NearbyStatus {
    /// Android 17: whether Mara may use the local network.
    allowed: bool,
    name: String,
    /// The pairing code being shown, and seconds left.
    code: Option<String>,
    code_left: u64,
    devices: Vec<Device>,
    /// This device's address, to type on another one if it isn't found automatically.
    address: Option<String>,
    error: Option<String>,
}

#[derive(Default)]
struct Seen {
    online: bool,
    last_sync: Option<u64>,
    error: Option<String>,
}

struct Runtime {
    app: AppHandle,
    nearby: Nearby,
    notes_dir: PathBuf,
    dir: PathBuf,
    port: u16,
    mdns: Option<ServiceDaemon>,
    /// The mDNS name this device is announced under (it changes with the key).
    announced: Mutex<Option<String>>,
    /// Addresses by device key (hex): found by mDNS (any device), or remembered (members).
    addrs: Mutex<HashMap<String, Vec<SocketAddr>>>,
    /// Devices announcing a pairing code: mDNS full name → addresses.
    hosts: Mutex<HashMap<String, Vec<SocketAddr>>>,
    seen: Mutex<HashMap<String, Seen>>,
    /// (woken, from a local edit).
    wake: Mutex<(bool, bool)>,
    cv: Condvar,
    error: Mutex<Option<String>>,
    slots: Arc<Slots>,
}

/// Incoming connections being answered: at most 16 in all and 2 per address.
#[derive(Default)]
struct Slots(Mutex<HashMap<IpAddr, usize>>);

struct Slot(Arc<Slots>, IpAddr);

impl Slots {
    fn take(self: &Arc<Self>, ip: IpAddr) -> Option<Slot> {
        let mut m = self.0.lock().unwrap();
        let total: usize = m.values().sum();
        let n = m.entry(ip).or_insert(0);
        if total >= 16 || *n >= 2 {
            if *n == 0 {
                m.remove(&ip);
            }
            return None;
        }
        *n += 1;
        Some(Slot(self.clone(), ip))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut m = self.0.0.lock().unwrap();
        if let Some(n) = m.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.1);
            }
        }
    }
}

static RT: OnceLock<Arc<Runtime>> = OnceLock::new();

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A name for this device in a new group; the user can change it.
fn device_name() -> String {
    #[cfg(target_os = "android")]
    return "Android device".into();
    #[cfg(not(target_os = "android"))]
    {
        let host = std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
            .map(|h| h.trim().to_owned())
            .filter(|h| !h.is_empty() && h != "localhost");
        host.unwrap_or_else(|| "Computer".into())
    }
}

/// This device's address on the local network (the interface used to reach it; nothing
/// is sent).
fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 168, 0, 1), 9)).ok()?;
    Some(s.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

fn lock_notes(wait: Duration) -> Option<MutexGuard<'static, ()>> {
    let until = Instant::now() + wait;
    loop {
        match NOTES_LOCK.try_lock() {
            Ok(g) => return Some(g),
            Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => return None,
        }
    }
}

/// Start nearby sync (once, at app start).
pub fn start(app: &AppHandle, dir: PathBuf, notes_dir: PathBuf) {
    let nearby = match Nearby::open(&dir, &device_name()) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("nearby sync off: {e}");
            return;
        }
    };
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)));
    let listener = match listener {
        Ok(l) => l,
        Err(e) => {
            eprintln!("nearby sync off: can't listen: {e}");
            return;
        }
    };
    let port = listener.local_addr().map_or(0, |a| a.port());
    let addrs = std::fs::read(dir.join("addresses.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let rt = Arc::new(Runtime {
        app: app.clone(),
        nearby,
        notes_dir,
        dir,
        port,
        mdns: ServiceDaemon::new().ok(),
        announced: Mutex::new(None),
        addrs: Mutex::new(addrs),
        hosts: Mutex::new(HashMap::new()),
        seen: Mutex::new(HashMap::new()),
        // Manual only: no pass until "Sync now".
        wake: Mutex::new((crate::sync::auto_interval().is_some(), false)),
        cv: Condvar::new(),
        error: Mutex::new(None),
        slots: Arc::default(),
    });
    let _ = RT.set(rt.clone());
    rt.announce();
    let r = rt.clone();
    std::thread::spawn(move || r.browse());
    let r = rt.clone();
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            // A few connections at once, and two per address: strangers on the network
            // can't pile up threads (review R2).
            let Some(slot) = tcp.peer_addr().ok().and_then(|a| r.slots.take(a.ip())) else {
                continue;
            };
            let r = r.clone();
            std::thread::spawn(move || {
                r.incoming(tcp);
                drop(slot);
            });
        }
    });
    std::thread::spawn(move || rt.run());
}

/// The interval setting changed: measure the wait again (no pass is forced).
pub fn recheck() {
    if let Some(rt) = RT.get() {
        let _w = rt.wake.lock().unwrap();
        rt.cv.notify_one();
    }
}

/// A local edit or "Sync now": sync with nearby devices soon, this device calling.
pub fn nudge() {
    if let Some(rt) = RT.get() {
        let mut w = rt.wake.lock().unwrap();
        *w = (true, true);
        rt.cv.notify_one();
    }
}

impl Runtime {
    fn local(&self) -> Result<AppLocal, String> {
        let store = NoteStore::open(&self.notes_dir).map_err(|e| e.to_string())?;
        Ok(AppLocal {
            app: self.app.clone(),
            dir: DirLocal { store },
        })
    }

    fn me(&self) -> String {
        to_hex(&self.nearby.key())
    }

    fn emit(&self) {
        let _ = self.app.emit("mara-nearby-status", ());
    }

    fn wake(&self) {
        let mut w = self.wake.lock().unwrap();
        w.0 = true;
        self.cv.notify_one();
    }

    /// Announce this device (again, after pairing starts or stops, or a new key).
    fn announce(&self) {
        let Some(mdns) = &self.mdns else { return };
        let me = self.me();
        let instance = &me[..16];
        let pairing = if self.nearby.pairing_code().is_some() {
            "1"
        } else {
            "0"
        };
        let props = [("k", me.as_str()), ("p", pairing)];
        let host = format!("mara-{instance}.local.");
        if let Ok(info) = ServiceInfo::new(SERVICE, instance, &host, "", self.port, &props[..]) {
            let mut announced = self.announced.lock().unwrap();
            if let Some(old) = announced
                .as_deref()
                .filter(|old| *old != info.get_fullname())
            {
                let _ = mdns.unregister(old);
            }
            *announced = Some(info.get_fullname().to_owned());
            let _ = mdns.register(info.enable_addr_auto());
        }
    }

    fn browse(&self) {
        let Some(mdns) = &self.mdns else { return };
        let Ok(events) = mdns.browse(SERVICE) else {
            return;
        };
        while let Ok(event) = events.recv() {
            match event {
                ServiceEvent::ServiceResolved(s) => {
                    let Some(key) = s.get_property_val_str("k").map(str::to_owned) else {
                        continue;
                    };
                    if key == self.me() {
                        continue;
                    }
                    let mut addrs: Vec<SocketAddr> = s
                        .addresses
                        .iter()
                        .map(|a| SocketAddr::new(a.to_ip_addr(), s.port))
                        .collect();
                    addrs.sort_by_key(|a| !a.is_ipv4()); // IPv4 first: the listener is IPv4
                    let pairing = s.get_property_val_str("p") == Some("1");
                    {
                        let mut hosts = self.hosts.lock().unwrap();
                        if pairing {
                            hosts.insert(s.fullname.clone(), addrs.clone());
                        } else {
                            hosts.remove(&s.fullname);
                        }
                    }
                    // Kept even for devices not (yet) paired: one that pairs with this
                    // device next is reachable at once.
                    self.remember(&key, addrs);
                    if self.others().iter().any(|(k, _)| *k == key)
                        && crate::sync::auto_interval().is_some()
                    {
                        self.wake();
                    }
                }
                ServiceEvent::ServiceRemoved(_, fullname) => {
                    self.hosts.lock().unwrap().remove(&fullname);
                }
                _ => {}
            }
        }
    }

    fn others(&self) -> Vec<(String, String)> {
        self.nearby.others()
    }

    /// Note where a device was seen. Addresses are added in front of the known ones, not
    /// put in their place: an announcement can be forged, and the right device is the one
    /// whose key answers (review R6). Bounded per device and in all.
    fn remember(&self, key: &str, found: Vec<SocketAddr>) {
        if key.len() != 64 || keys::from_hex(key).is_none() {
            return;
        }
        let changed = {
            let mut addrs = self.addrs.lock().unwrap();
            if !addrs.contains_key(key) && addrs.len() >= MAX_DEVICES_SEEN {
                return;
            }
            let list = addrs.entry(key.to_owned()).or_default();
            let before = list.clone();
            for a in found.into_iter().rev() {
                list.retain(|x| *x != a);
                list.insert(0, a);
            }
            list.truncate(MAX_ADDRS);
            *list != before
        };
        if changed {
            self.save_addrs();
        }
    }

    /// Save members' addresses, for networks that block multicast.
    fn save_addrs(&self) {
        let members: std::collections::BTreeSet<String> =
            self.others().into_iter().map(|(k, _)| k).collect();
        let addrs = self.addrs.lock().unwrap();
        let saved: HashMap<&String, &Vec<SocketAddr>> =
            addrs.iter().filter(|(k, _)| members.contains(*k)).collect();
        if let Ok(json) = serde_json::to_vec_pretty(&saved) {
            let _ = std::fs::write(self.dir.join("addresses.json"), json);
        }
    }

    fn allowed(&self, ask: bool) -> bool {
        tauri_plugin_mara_nearby::local_network(&self.app, ask)
    }

    fn record(&self, key: &str, result: Result<Report, String>) {
        let name = self
            .others()
            .into_iter()
            .find(|(k, _)| k == key)
            .map_or_else(|| "a nearby device".to_owned(), |(_, n)| n);
        crate::sync_log::record(now_secs(), &name, result.as_ref().map_err(String::as_str));
        let mut changed = false;
        {
            let mut seen = self.seen.lock().unwrap();
            let s = seen.entry(key.to_owned()).or_default();
            match result {
                Ok(r) => {
                    s.online = true;
                    s.last_sync = Some(now_secs());
                    s.error = None;
                    changed =
                        !(r.created.is_empty() && r.changed.is_empty() && r.deleted.is_empty());
                }
                Err(e) => {
                    s.online = false;
                    s.error = Some(e);
                }
            }
        }
        if changed {
            let _ = self.app.emit("mara-notes-changed", ());
        }
        self.emit();
    }

    fn incoming(&self, tcp: TcpStream) {
        let local = match self.local() {
            Ok(l) => l,
            Err(_) => return,
        };
        // The notes lock is taken only after the peer proved it's a member (review R2).
        match self.nearby.answer(&local, || lock_notes(LOCK_WAIT), tcp) {
            Ok(Answered::Paired { .. }) => {
                self.announce(); // the code is used up
                self.save_addrs();
                self.emit();
                self.wake();
            }
            Ok(Answered::Synced { key, report }) => self.record(&to_hex(&key), Ok(report)),
            Err(_) => self.emit(), // a refused or broken attempt; shown on the other side
        }
    }

    fn connect(addrs: &[SocketAddr]) -> Result<TcpStream, String> {
        let mut last = "no address known".to_owned();
        for a in addrs {
            match TcpStream::connect_timeout(a, CONNECT_TIMEOUT) {
                Ok(s) => return Ok(s),
                Err(e) => last = e.to_string(),
            }
        }
        Err(format!("not reachable ({last})"))
    }

    fn run(&self) {
        loop {
            let edited = {
                let since = Instant::now();
                let mut w = self.wake.lock().unwrap();
                while !w.0 {
                    match crate::sync::auto_interval() {
                        None => w = self.cv.wait(w).unwrap(),
                        Some(every) => {
                            let left = every.saturating_sub(since.elapsed());
                            if left.is_zero() {
                                break;
                            }
                            w = self.cv.wait_timeout(w, left).unwrap().0;
                        }
                    }
                }
                let edited = w.1;
                *w = (false, false);
                edited
            };
            if !self.allowed(false) {
                continue;
            }
            let me = self.me();
            for (key, _) in self.others() {
                // On the timer the lower key calls; the higher one waits, unless that device
                // hasn't reached it lately (one may be unreachable: NAT, a firewall). After
                // an edit, this device calls.
                let recent = |s: &Seen| {
                    s.last_sync.is_some_and(|t| {
                        let every = crate::sync::auto_interval().unwrap_or(INTERVAL);
                        now_secs() < t + 2 * every.as_secs()
                    })
                };
                if !edited && key < me && self.seen.lock().unwrap().get(&key).is_some_and(recent) {
                    continue;
                }
                let addrs = self
                    .addrs
                    .lock()
                    .unwrap()
                    .get(&key)
                    .cloned()
                    .unwrap_or_default();
                if addrs.is_empty() {
                    continue;
                }
                let want: Option<Key> = keys::from_hex(&key).and_then(|k| k.try_into().ok());
                let local = self.local();
                let result = local.and_then(|local| {
                    // Each known address in turn: one may be stale or forged (another device
                    // answers there). The notes lock is taken only once the peer is proven.
                    let mut last = Err("no address known".to_owned());
                    for a in &addrs {
                        last = TcpStream::connect_timeout(a, CONNECT_TIMEOUT)
                            .map_err(|e| format!("not reachable ({e})"))
                            .and_then(|tcp| {
                                self.nearby.sync(
                                    &local,
                                    want.as_ref(),
                                    || Some(NOTES_LOCK.lock().unwrap_or_else(|e| e.into_inner())),
                                    tcp,
                                )
                            })
                            .map(|(_, r)| r);
                        let retry = last.as_ref().is_err_and(|e| {
                            e.starts_with("not reachable") || e.contains("different device")
                        });
                        if !retry {
                            break;
                        }
                    }
                    last
                });
                if let Err(e) = &result
                    && e.contains("removed from your group")
                {
                    self.announce(); // a new key after leaving
                }
                self.record(&key, result);
            }
        }
    }

    fn status(&self) -> NearbyStatus {
        let me = self.me();
        let group = self.nearby.group();
        let seen = self.seen.lock().unwrap();
        let devices = self
            .others()
            .into_iter()
            .map(|(key, name)| {
                let s = seen.get(&key);
                Device {
                    online: s.is_some_and(|s| s.online),
                    last_sync: s.and_then(|s| s.last_sync),
                    error: s.and_then(|s| s.error.clone()),
                    key,
                    name,
                }
            })
            .collect();
        let pairing = self.nearby.pairing_code();
        NearbyStatus {
            allowed: self.allowed(false),
            name: group
                .members
                .get(&me)
                .map(|m| m.name.clone())
                .unwrap_or_default(),
            code_left: pairing.as_ref().map_or(0, |(_, left)| left.as_secs()),
            code: pairing.map(|(code, _)| code),
            devices,
            address: local_ip().map(|ip| SocketAddr::new(ip, self.port).to_string()),
            error: self.error.lock().unwrap().clone(),
        }
    }
}

fn rt() -> Result<&'static Arc<Runtime>, String> {
    RT.get()
        .ok_or_else(|| "nearby sync isn't running".to_owned())
}

#[tauri::command]
pub fn nearby_status() -> Result<NearbyStatus, String> {
    Ok(rt()?.status())
}

/// Show a pairing code for another device to enter.
#[tauri::command(async)]
pub fn nearby_pair_start() -> Result<NearbyStatus, String> {
    let rt = rt()?;
    if !rt.allowed(true) {
        return Err(crate::sync::LOCAL_DENIED.into());
    }
    rt.nearby.start_pairing()?;
    rt.announce();
    Ok(rt.status())
}

#[tauri::command]
pub fn nearby_pair_stop() -> Result<NearbyStatus, String> {
    let rt = rt()?;
    rt.nearby.stop_pairing();
    rt.announce();
    Ok(rt.status())
}

/// Join the device showing `code`: found on the network, or at `address` if given.
#[tauri::command(async)]
pub fn nearby_join(code: String, address: Option<String>) -> Result<NearbyStatus, String> {
    let rt = rt()?;
    if !rt.allowed(true) {
        return Err(crate::sync::LOCAL_DENIED.into());
    }
    let mut candidates: Vec<Vec<SocketAddr>> = Vec::new();
    if let Some(a) = address.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        let addr = a
            .parse::<SocketAddr>()
            .or_else(|_| a.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, PORT)))
            .map_err(|_| {
                format!("{a} isn't an address like 192.168.0.12 or 192.168.0.12:{PORT}")
            })?;
        candidates.push(vec![addr]);
    } else {
        let until = Instant::now() + FIND_WAIT;
        while candidates.is_empty() && Instant::now() < until {
            candidates = rt.hosts.lock().unwrap().values().cloned().collect();
            if candidates.is_empty() {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        if candidates.is_empty() {
            return Err("No device showing a pairing code was found. Check that both are on the same network, or enter the other device's address.".into());
        }
    }
    let mut last = String::new();
    for addrs in candidates {
        match Runtime::connect(&addrs).and_then(|tcp| rt.nearby.join(tcp, &code)) {
            Ok((key, _)) => {
                rt.remember(&to_hex(&key), addrs);
                rt.save_addrs();
                rt.wake();
                return Ok(rt.status());
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[tauri::command]
pub fn nearby_rename(name: String) -> Result<NearbyStatus, String> {
    let rt = rt()?;
    rt.nearby.set_name(&name)?;
    rt.wake(); // tell the others
    Ok(rt.status())
}

/// Remove another device from the group (on every device it reaches).
#[tauri::command]
pub fn nearby_remove(key: String) -> Result<NearbyStatus, String> {
    let rt = rt()?;
    rt.nearby.remove(&key)?;
    rt.addrs.lock().unwrap().remove(&key);
    rt.seen.lock().unwrap().remove(&key);
    rt.wake();
    Ok(rt.status())
}

/// Leave the group: this device forgets the others and gets a new key.
#[tauri::command]
pub fn nearby_leave() -> Result<NearbyStatus, String> {
    let rt = rt()?;
    rt.nearby.leave()?;
    rt.addrs.lock().unwrap().clear();
    rt.seen.lock().unwrap().clear();
    let _ = std::fs::remove_file(rt.dir.join("addresses.json"));
    rt.announce();
    Ok(rt.status())
}
