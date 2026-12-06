# Plan: Nearby sync (paired devices on the same network), next to server sync

- status: done
- owner: Claude Code (claude-opus-5-5) · created: 2026-12-06
- build: **mara-sync** only (ADR 0007). `mara` stays local-only; `mara-server` unchanged.

## Goal

Two ways to sync in Mara Sync, usable together (user, 2026-12-06):

1. **Nearby (new):** pair your devices once with a short code; from then on, paired devices
   on the same network find each other and sync with no server. On Android, Mara can keep
   running in the background, so a phone that comes home picks up the PC's changes without
   being opened.
2. **Server (exists, ADR 0010/0011):** an address running `mara-server`, an account on it.

Both use the same merging (Yjs, ADR 0005): when two devices meet, each sends what the other
lacks, so nothing is lost and it doesn't matter which edited last (user agreed, replacing
"the latest device pushes").

## Context and constraints

- Nearby sync means both devices running at once. Android pauses background apps; staying
  reachable there needs a foreground service, which Android always shows as a notification.
- **Android 17 (target SDK 37, which we target):** any local-network connection or mDNS
  needs the runtime permission `ACCESS_LOCAL_NETWORK`, or it fails silently. This already
  affects **server sync to a LAN server** on Android 17 phones (`docs/SYNC-TEST.md`), so it
  is step 1 and lands first.
  Source: developer.android.com/privacy-and-security/local-network-permission.
- Android 15+: foreground services of type `dataSync` stop after 6 h per day; a service
  that keeps paired devices connected fits type `connectedDevice` (no such cap). Its exact
  prerequisite permissions are checked in step 6 before building on it.
- Crypto rule (AGENTS.md §10): no invented crypto, well-reviewed libraries. Transport uses
  **rustls** (already in the sync build via `ureq`, audited) with pinned device keys.
  Pairing with a short typed code needs a PAKE, else a fake device can brute-force the code
  offline from one handshake; the candidate `spake2` (RustCrypto, magic-wormhole's
  algorithm) is **not independently audited**: user decision, question 2.
- `gen/android` is generated and git-ignored: Android code goes in a local Tauri plugin in
  the repo (knowledge `tauri-2-apps.md:93-113`).

## Prior art

- `tauri-2-apps.md:93-113` (two Android packages, patch generated projects by script);
  `tauri-2-apps.md:168-184` (desktop-only plugin APIs break Android: type-check Android).
- KB: no match for Android foreground services, mDNS, PAKE pairing.
- In repo: `crates/mara-sync/src/engine.rs` `Local` trait (notes access, open note routed
  through the app) and its delete rule ("known before, gone now; an edit beats a delete").
- `mara-core` already computes state vectors and diffs (`lib.rs` test
  `incremental_updates_merge`).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Engine | `crates/mara-sync/src/engine.rs` `Local`, `sync_once` | reuse notes access + delete rule |
| App loop | `app/src-tauri/src/sync.rs` `start`, `run`, `AppLocal` | add the nearby loop beside the server one |
| Sync UI | `app/src/sync/panel.ts` | panel gets "Nearby devices" + "Server" |
| Android | `scripts/android-variant.sh`, `docs/dev/ANDROID.md` | manifest patching, sync APK |
| Docs | ADR 0010/0011, `docs/SYNC-TEST.md` | protocol and test guide |

## Approach

- **Device group.** Pairing a device adds it to *your group*: any two devices in the group
  sync with each other (not only the pair that was linked), like "the same account". The
  group is a list of members (device public key, name) plus a list of removed keys; both
  lists merge by union on every meeting (removed wins), so a phone paired with the PC also
  trusts the laptop paired with the PC, and removing a device spreads too. A device that
  finds itself removed leaves: it forgets the group and makes a new key.
- **Pairing.** Device A: *Pair a device* shows a **4-character code** for 2 minutes. Device
  B: *Enter code*. Over the TLS connection (each side's device key, not yet trusted), B
  sends HMAC(code, both keys) and A answers likewise; then they exchange the group. A
  wrong code ends the session; 3 failures end pairing mode; a code works once. Afterwards
  both list each other by device name. QR later (user: code first). **Accepted risk**
  (user, 2026-12-06: "just living in the local network"): 4 characters are ~20 bits, so an
  attacker on the same network, active during the pairing minute, who intercepts the
  connection could crack the code and sit in the middle. A passive listener learns
  nothing. A PAKE (spake2) would close this; declined to avoid the dependency.
- **Finding devices.** Each device announces `_mara._tcp` on the network (mDNS) with a
  random group-scoped ID, no names; plus remembers each peer's last address and tries it
  directly (routers that block multicast).
- **Connection.** TLS 1.3 (rustls, ring), both sides present their Ed25519 device key as a
  raw public key (RFC 7250, no certificates); each accepts only keys in the group. Unknown
  devices are dropped before any note data.
- **Exchange (per connection, per note).** Send note IDs with their state vectors; each side
  answers with the diff the other lacks, appended through `Local::append_remote` (so the
  open note updates live, as with server sync). Missing images/media by hash. Deletes: per
  peer, remember which notes both had; "known to both last time, gone here now" = deleted
  here, unless the other side edited it since (same rule as the server).
- **Both paradigms at once.** Records that arrive from a peer are appended like any remote
  record; the server pass then pushes them (the server deduplicates). So a device on both
  relays between them.
- **When.** On finding a peer, 2 s after a local edit, every 15 s while peers are around,
  on "Sync now".
- **Android background.** Setting *Keep syncing in the background* (off by default): a
  foreground service (notification "Mara is syncing with your devices") keeps the app
  alive and holds a multicast lock; when Wi-Fi comes back, discovery restarts.
- **Desktop.** A setting *Keep running in the tray when closed* (off by default, user):
  when on, closing the window hides Mara Sync to the tray so nearby devices can still
  reach it; Quit in the tray menu exits.

## Steps

- [x] 1. Android 17 local-network permission for the sync APK (helps server sync too):
  manifest + runtime request before first LAN use (`scripts/android-variant.sh`, sync
  panel). Verify on the Android 17 emulator against `just server-lan`.
- [x] 2. Peer exchange protocol over any byte stream, plain, in `crates/mara-sync/src/peer.rs`
  (+ `Local::state_vector`/`diff`). Tests: two `DirLocal` devices over an in-memory pipe:
  new notes, edits both ways, same box edited on both, deletes, edit-beats-delete, media,
  three devices in a chain.
- [x] 3. Device keys, group file, TLS with pinned keys (`peer/tls.rs`); pairing with the
  code (`peer/pair.rs`). Tests: wrong code fails, outsider refused, group spreads.
- [x] 4. Network: listener, mDNS announce/browse, last-address fallback, the nearby loop in
  `app/src-tauri/src/sync.rs`. Check with two desktop instances (`MARA_DATA_DIR`).
- [x] 5. UI + desktop tray option (`tauri` `tray-icon` feature: ask, it's a dependency
  change): sync panel split into **Nearby devices** (pair, enter code, list with
  online/last synced, unpair) and **Server** (as now). UI tests.
- [x] 6. Android plugin (`app/src-tauri/plugins/mara-nearby/`, Kotlin): foreground
  service (`connectedDevice`), multicast lock, Wi-Fi change → restart discovery,
  notification permission. Check on the emulator; user checks on the phone.
- [x] 7. Docs: ADR 0022 (nearby sync), ARCHITECTURE, `SYNC-TEST.md` gets a Nearby part,
  STATUS. `just check`, `just boundary` (mara has none of it).

## Verification

- Rust tests for the exchange, pairing and refusal (steps 2–3), in `cargo test`.
- Two desktop instances on this PC pair and sync (step 4).
- Emulator ↔ PC: the emulator's NAT hides mDNS, so the direct-address path is checked
  there; real discovery is checked by the user with the phone (`SYNC-TEST.md`).
- Then the user's combined test: server and nearby (user: test both together).

## Risks and open questions

- Multicast blocked (guest Wi-Fi, "AP isolation"): direct address helps only after a first
  meeting; pairing then needs both on a network that allows it.
- Windows asks to allow Mara Sync through the firewall on first listen (expected; say so
  in the guide).
- Removing a lost device: *Unpair* on a device leaves the group; to lock out a lost phone,
  *Reset group* on a remaining device makes a new group and re-pairs the others (simple,
  documented; no revocation lists).
- Android may still stop a foreground service in extreme memory pressure; then sync
  resumes when Mara is opened.
- Size: the largest plan so far (Rust protocol + crypto + network + Kotlin). Steps 1–5
  work without step 6; each step is usable and committed on its own.

## Log

- 2026-12-06: drafted after the user's two-paradigm request and answers (pairing by code,
  same network, background on Android, test both together).
- 2026-12-06: approved. User: pairing by typed code (spake2 fine if the license allows
  commercial use), one device group, desktop tray option off by default, **ask before
  each new dependency**. Testing waits until both paradigms are built.
- 2026-12-06: step 1 done. Confirmed on an Android 17 emulator (AVD `mara_a17`): without
  the permission, connecting to a server on the device's network times out after 60 s
  ("timeout: global"). Plugin `app/src-tauri/plugins/nearby` (Kotlin `NearbyPlugin`,
  ACCESS_LOCAL_NETWORK in its manifest, so only the sync APK has it) + `sync.rs`
  `is_local_server`/`allow_network`. Checked: dialog on Connect; Don't allow → message at
  once; Allow → connects; revoked → asks at start; Sync now asks again; Android 16 → no
  dialog, connects. Gotcha: the host's LAN IP is beyond the emulator's NAT and counts as
  not local; use `10.0.2.2`. `tauri-plugin` (build) approved by the user (already in the
  lockfile).
- 2026-12-06: step 2 done. `crates/mara-sync/src/peer.rs` (`sync_with` drives, `serve`
  answers; message table in its header), `Local::token/state_vector/diff/is_news`,
  `mara_core::Note::state_vector/diff/is_news`. Two findings: (1) a Yjs state vector
  counts insertions only, so "equal state vectors" can't tell two copies are the same;
  notes are exchanged when either side's *file* changed since the last meeting (per-peer
  `Seen {mine, theirs}` tokens = file length + mtime). (2) every diff carries the whole
  delete set, so the receiver appends only updates that change its snapshot, else two
  devices append the same deletions to each other forever. Notes still missing an image
  are left out of the final tokens, so the next meeting retries them. Tests:
  `crates/mara-server/tests/nearby.rs` (7; there because that crate's tests already have
  yrs, no new dev-dependency).
- 2026-12-06: step 3 decisions (user): pairing code of **4 characters, no spake2** (risk
  above accepted); `rustls` + `ring` as direct dependencies of mara-sync (already compiled
  in at the same versions: no new code); `mdns-sd` 0.22 approved for step 4. No `rcgen`:
  raw public keys need no certificates.
- 2026-12-06: step 3 done. `crates/mara-sync/src/peer/` `group.rs` (Ed25519 key via ring,
  group = members + removed, union merge, newest name wins), `link.rs` (rustls TLS 1.3 with
  raw public keys both ways, ALPN `mara-nearby/1`, 30 s timeouts; membership checked after
  the handshake), `nearby.rs` (`Nearby`: `start_pairing`/`join`/`answer`/`sync`/`remove`/
  `leave`; protocol in its header). A removed device can't be re-added under its old key
  (removal spreads), so it leaves and pairs again with a new one. Tests: 4 more in
  `crates/mara-server/tests/nearby.rs` (pair + sync over TLS either way, wrong codes and
  the 3-try limit, single-use code, outsiders refused both ways, group and removal spread).
- 2026-12-06: step 4 done. `app/src-tauri/src/nearby.rs` (listener, mDNS via mdns-sd
  0.22.1 with default features off, remembered addresses, sync loop, commands
  `nearby_*`); `sync::NOTES_LOCK` shared with the server pass (an incoming exchange waits
  5 s for it, then lets the caller retry). Timer rule: only the lower key calls on the
  15 s timer; after a local edit the editing device calls. Verified with two
  `MARA_DATA_DIR` instances driven over the inspector: pairing found over mDNS (< 1 s),
  notes both ways, rename spreads, a removed device is refused. Found and fixed there:
  an mDNS sighting before pairing was dropped, so the host had no address to call; all
  sightings are now kept in memory (members' saved). Creating a note doesn't nudge (the
  first edit does), same as server sync.
- 2026-12-06: step 5, UI part done (`app/src/sync/panel.ts`): the Sync panel has a
  "Nearby devices" section (devices with a dot, last sync, remove ×; Pair a device shows
  the code with a countdown and this device's address; Enter a code, with an address
  field under "Not found?"; rename this device) above a "Server" section (the connect
  form moved to its own view). Problems other than "not reachable" are shown under the
  device row. Checked in the real webview (inspector pictures). Tray option still to do:
  it needs Tauri's `tray-icon` feature (ask first).
- 2026-12-06: step 5 done with the tray (user OK'd Tauri's `tray-icon`, 2026-12-06; adds
  `tray-icon`, `libappindicator`(-sys), `libloading`, mara-sync only). `app/src-tauri/src/tray.rs`:
  option file `sync/tray`; closing the window hides it while on; tray menu Open / Quit.
  On Linux the AppIndicator library is loaded at run time and the crate panics if it's
  missing, so the icon is built only once the option is on, inside `catch_unwind`, and
  the switch shows an error instead. The icon is built once and then only hidden: a
  second icon under the same id collided with the hidden one and never showed (seen on
  KDE via `busctl` StatusNotifierItem `Status`). Not checked: hiding on the window's
  close button (needs a real click; the webview may not close itself) and the menu.
- 2026-12-06: step 6 research (not built yet). `connectedDevice` needs
  `FOREGROUND_SERVICE_CONNECTED_DEVICE` plus one qualifying permission;
  `CHANGE_WIFI_MULTICAST_STATE` (needed anyway for the multicast lock) qualifies
  (developer.android.com/develop/background-work/services/fgs/service-types). tao 0.37
  starts Rust `main()` only on the *first* activity create (`onFirstActivityCreate`,
  `ndk_glue.rs`), so a service-kept process keeps one Rust runtime across activity
  re-creates; check `setup` re-running `nearby::start` (port already bound) before relying
  on it. Plan: reuse `sync_tray` on Android as "Keep syncing in the background" (service
  on/off, POST_NOTIFICATIONS asked when turned on); mdns-sd watches interface changes
  itself, so no Kotlin network callback unless the emulator check shows otherwise.
- 2026-12-06: step 6 done. `plugins/nearby/android/.../SyncService.kt` (foreground service,
  `connectedDevice`, low-importance notification, not sticky) and `NearbyPlugin.kt`
  (`setBackground` command asking for notifications first; multicast lock held from plugin
  load). Rust: `app/src-tauri/src/background.rs` (Android twin of `tray.rs`; option file
  `sync/background`; restarts the service at app start), one command `sync_background`
  for both (renamed from `sync_tray`); the panel's switch reads "Keep syncing in the
  background" on Android. No Kotlin Wi-Fi callback: mdns-sd follows interface changes and
  the loop retries every 15 s. Timer rule changed: the higher key also calls unless the
  lower one synced with it in the last 30 s (one side may be unreachable: NAT, firewall;
  found with the emulator, which the PC can't reach). Checked on the API 37 emulator:
  notification question shown, service foreground with type 0x10, paired with a desktop
  instance by address (`10.0.2.2:8790`); a note made on the PC arrived while the launcher
  was on top; with the option off a control note did not (app frozen). KB:
  `android-apps.md` "connectedDevice foreground service".
- 2026-12-06: step 7 done: ADR 0022, `docs/SYNC-TEST.md` section 5 (Nearby devices),
  ARCHITECTURE, STATUS. Left for the user: the combined test on real devices.
