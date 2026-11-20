# Plan: Sync phase 1: server and plain (unencrypted) sync

- status: done (approved 2026-11-20); Android part of step 6 deferred (see Log)
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-20
- builds: **mara-sync** (client crate + app feature + sync-only UI) and **mara-server**.
  `mara` stays untouched; the boundary checks (Rust *and* a new UI-bundle check) prove it.
- design: `docs/plans/0004-sync-design.md` (approved). This is its phase 1.

## Goal

Two devices running `mara-sync` and pointed at one `mara-server` keep a user's notes in step:
edits made on either device (including offline) show up on the other within seconds, and
images follow. No encryption yet (phase 2), but login already uses the password-derived
`auth` key, so phase 2 changes no accounts.

## Out of scope

Encrypted targets, the index note, recovery codes (phase 2); snapshots/compaction on the
server and password change (phase 3); TLS inside the server (use a reverse proxy for now);
folders; WebSocket push.

## Server (`crates/mara-server`)

- `mara-server serve --data <dir> --listen 0.0.0.0:8787` and
  `mara-server add-user <name>` (prompts for the password and stores
  `{salt, SHA-256(auth)}`; the client derives `auth` with Argon2id, design §Keys).
- Storage, per user: `<data>/<user>/notes/<note-id>/records` (append-only, length-prefixed
  records; a record's number is its index) and `<data>/<user>/blobs/<sha256>`.
  Records are deduplicated per note by hash, so a re-sent record is harmless.
- Endpoints (bearer token from login; JSON for control, raw bytes for content):
  `POST /v1/login` · `GET /v1/notes` (IDs and record counts) ·
  `GET|POST /v1/notes/{id}/records?after=N` · `HEAD|PUT|GET /v1/blobs/{sha256}`.
- Libraries: `axum` 0.8, `tokio` (rt, net, fs), `serde` + `serde_json`, `sha2`.

## Client (`crates/mara-sync`, compiled into `mara-sync` only)

- A background thread (like autosave): every 15 s, on app focus, and soon after a local
  edit, it pushes each note's new local records and blobs, then pulls new remote records.
- Remote records are appended to the local note file. If the note is open, Rust applies
  them to its `yrs` copy and emits a Tauri event, and the UI applies them with a `remote` origin
  (not re-sent, not undoable).
- Per-target state (`<data dir>/mara/sync/<target>.json`): per note, local bytes already
  pushed and remote records already pulled. A record pulled from the server isn't pushed
  back (and the server would ignore it anyway).
- Libraries: `ureq` 3 (blocking HTTP, rustls), `serde_json`, `argon2` 0.6, `hkdf` 0.13,
  `sha2`.
- Settings (UI, sync build only): server address, username, password, a "Connected · last
  synced 10:42" line, and a disabled "Encrypt (coming soon)" switch. It warns before sending
  a password over `http://` to anything other than `localhost`/LAN addresses.

## Keeping sync UI out of `mara`

The canvas UI is shared, so sync UI code must not ship in `mara`'s bundle either:
`src/sync/` is imported only behind `import.meta.env.VITE_MARA_SYNC`, and the sync build's
config overlay runs `npm run build -- --mode sync`. New check: build `mara`'s bundle and
fail if it contains sync-UI markers (added to `scripts/check-boundary.sh`).

## Dependencies to approve

| Crate | Where | Why |
|---|---|---|
| `axum` 0.8, `tokio` 1 | server | HTTP server |
| `serde_json` 1 | server, client | JSON control messages |
| `ureq` 3 (rustls) | client | small blocking HTTPS client |
| `argon2` 0.6, `hkdf` 0.13 | client | key derivation (design §Keys) |
| `sha2` 0.11 | server, client | already used by mara-core |

All MIT or MIT/Apache-2.0. None reach `mara`; the boundary check already forbids `argon2`,
`hyper`, `rustls` and friends there.

## Steps

- [x] 1. Server: storage, accounts CLI, endpoints; tests against a temp dir (login, push/pull, dedupe, blobs, auth failures).
- [x] 2. Client crate: key derivation, HTTP calls, sync loop over a `NoteStore`; tests against an in-process server.
- [x] 3. **Two-device test:** two temp `NoteStore`s + one server; edits on A appear on B; offline edits on both merge; an image added on A is readable on B.
- [x] 4. App (feature `sync`): start the sync thread, push remote records into the open note (Tauri event), settings panel (sync-only bundle).
- [x] 5. Boundary check extended to the UI bundle; CI builds `mara-sync` and `mara-server`.
- [x] 6. Real-app check: two `mara-sync` instances (separate data dirs) on this machine plus a local server; edit in one, see it in the other. Android emulator as the second device if practical.
- [x] 7. Docs: ADR(s) for the protocol, ARCHITECTURE, a self-hosting guide (`docs/SELF_HOSTING.md`), STATUS.

## Verification

Server and client tests; the two-device test; `just check` (boundary for Rust and UI);
real two-instance run; `mara` release size unchanged.

## Risks and open questions

- **Running two app instances on one machine** needs separate data dirs: add a
  `MARA_DATA_DIR` override (debug builds only).
- **Argon2id cost on Android:** start at 64 MiB / 3 passes and measure on the emulator.
- **Many notes:** v1 syncs every note each cycle using cheap counts; fine for hundreds.
  Revisit for thousands.
- **Conflicts:** none at the data level (Yjs merges). A note deleted on one device but edited
  on another needs a rule; proposal: deletion wins unless edited after it, decided in step 2.

## Log

- 2026-11-20: drafted while the user was away; nothing built.
- 2026-11-20: approved and executed (commits `a95cb45`, `4155755`, `3bfc618`, + docs).
  - Additions not in the draft: `getrandom` 0.3 in the server (salts, tokens; already in the tree via Tauri); a `generation` record (kind 3) in the note container so sync detects rewrites; the push reply's `accepted` count; key derivation shared with the server via `mara-sync` with `default-features = false`; `serde_json` (optional, sync feature) in the app; `[profile.dev.package.argon2] opt-level = 3`.
  - Bugs found by the two-device test and fixed: a locally deleted note was re-pulled at once from the pass's stale server list (undoing the delete everywhere); a freshly pulled note re-sent its blank first record. Also my own test helper deadlocked twice in yrs (`get_or_insert_map` inside a write transaction), the same pitfall as in plan 0003; the helper now takes the map as a parameter.
  - Verified: server tests 5, key/format 3, two-device tests 3 (create, offline merge both ways, image transfer, delete, edit-beats-delete, idle pass moves nothing, fresh note sends nothing, wrong password); `just check` incl. the new UI-bundle boundary check (proven to fail when sync UI is forced into mara). **Real app:** a `mara-sync` instance (own `MARA_DATA_DIR`) + local server + a command-line device: note pulled on startup (status "Synced"), a live edit appeared in the open note within one pass, the app's own edit reached the other device.
  - **Not done:** Android as a second device. `tauri android` projects are tied to one app ID (`gen/android/.../org/mara/app`), so `mara-sync` (`org.mara.sync`) can't be built for Android until there's a packaging decision (two generated projects, or regenerating per variant).
  - `mara` release: 5.97 MB (unchanged).
