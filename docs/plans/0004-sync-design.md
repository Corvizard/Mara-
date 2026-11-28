# Plan: Sync design for mara-sync and mara-server

- status: draft (awaiting approval); a design plan. Implementation comes in phases below,
  each built and verified on its own.
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-20
- builds: **mara-sync** (client crate + app feature) and **mara-server**. Nothing here
  enters `mara`; the boundary check enforces it.

## Goal

One user's notes stay in step across their devices through a server they host, optionally
end-to-end encrypted (ADR 0003, 0006), with almost no setup: enter the server address, a
username and a password, and it works.

## Building blocks already in place

- Notes are Yjs docs, so any devices' edits merge in any order (ADR 0005).
- Rust holds each open note's `yrs` copy (ADR 0008).
- Plan 0003's container splits a note into **small update records** and **content-addressed
  blobs**. Sync moves exactly those units.

## Design

### Server stores records, not files

Per user, per note, the server keeps an **append-only list of records**, each tagged with a
server sequence number, plus a blob store keyed by hash. A device:

1. **Pushes** records it made since its last push (and any blobs the server lacks).
2. **Pulls** records with a sequence number above the last one it saw, applies them (Yjs
   merges), and fetches blobs it lacks when they're shown.

Because Yjs updates commute, the server never merges or understands content. That is what
makes encrypted targets possible, and keeps the server tiny.

**Compaction:** a client can upload a compacted snapshot that replaces records up to some
sequence number (ADR 0005: compaction is client-side). Devices further behind than the
snapshot just start from it.

### Two target kinds (ADR 0006)

| | Plain target | Encrypted target |
|---|---|---|
| Record payload | Yjs update as-is | XChaCha20-Poly1305 (master key), random nonce |
| Blob ID | SHA-256 of bytes | HMAC-SHA-256 of bytes with a key derived from the master key (plain hashes would reveal identical files) |
| Note IDs on server | the note's ID | random opaque ID |
| Folder tree | mirrored as real directories (`<user>/<folders>/<note>`) | **hidden**: a per-user encrypted **index note** (itself a Yjs doc) maps opaque IDs to titles and folders; the server sees a flat list |

_Superseded 2026-11-28 by ADR 0014: a note's folder is `meta.folder` inside the note, so both target kinds store notes flat and no index note exists._
| Server can read notes | yes (self-hoster's choice) | no |

Both kinds use the same protocol; on encrypted targets the server never learns what it stores.

### Keys (ADR 0006, made concrete)

- `root = Argon2id(password, salt_user)`, with the salt kept on the server per username.
- `auth = HKDF-SHA256(root, "mara/auth")` → sent at login; the server stores
  `SHA-256(auth)` (auth is high-entropy, so a fast hash is fine; offline guessing still
  costs the full Argon2id per guess).
- `kek = HKDF-SHA256(root, "mara/kek")` → never leaves the device; unwraps the random
  256-bit **master key**, which the server stores wrapped (XChaCha20-Poly1305).
- Password change: re-wrap the master key and replace `SHA-256(auth)`; no note is re-encrypted.
- Optional recovery code: a second wrapping of the master key under a random code shown once.
- Plain targets use the same login (`auth`), just no master key.

### Transport

- **HTTPS + JSON for control, raw bytes for records and blobs.** Endpoints, roughly:
  `POST /login`, `GET /notes?since=`, `GET|POST /notes/{id}/records?after=`,
  `HEAD|PUT|GET /blobs/{id}`, `PUT /notes/{id}/snapshot`.
- **Change notification:** v1 polls (every 15 s while open, immediately on focus or edit).
  It is simple, works through any proxy, and is enough for one person's devices. A WebSocket
  push channel comes with collaboration, where live cursors need it.
- **TLS:** the server can serve TLS itself (`rustls`, certificate paths in config) or sit
  behind a reverse proxy (Caddy, nginx). The client warns before sending a password over
  plain `http://` to anything but `localhost`. On encrypted targets the content is safe
  either way, but the login could be replayed.

### Libraries (approval per phase, listed now for the overall picture)

| Where | Crate | Why |
|---|---|---|
| mara-server | `axum` (on `tokio`, `hyper`) | Standard, well-maintained HTTP server; size matters less on a server |
| mara-server | `rustls` via `axum-server` | Optional built-in TLS |
| mara-sync | `ureq` (blocking, `rustls`) | Small HTTP client; runs on a background thread like autosave, so no async runtime work |
| mara-sync | `argon2`, `hkdf`, `sha2`, `hmac`, `chacha20poly1305` (all RustCrypto) | Reviewed, pure-Rust primitives; no custom crypto |
| both | `serde_json` | JSON control messages |

The boundary check already forbids all of these in `mara`.

## Phases (each its own plan, built and verified separately)

1. **Server skeleton + plain sync:** accounts, records, blobs, polling client, settings
   screen in `mara-sync` (server address, username, password, encryption on/off). Two
   local instances sync through a local server in an automated test.
2. **Encrypted targets:** keys, record and blob encryption, the index note, recovery code.
   Tests prove the server's stored bytes contain no plaintext (titles, text, file names).
3. **Snapshots/compaction** on the server, and password change.
4. Later: WebSocket push, then collaboration (sharing a note means sharing its key with
   another user; a separate design).

## Verification (for the phases)

- Automated two-device test: edits on A appear on B; offline edits on both merge.
- Encrypted target test: scan the server's data directory for known plaintext and expect
  no match.
- Boundary check still passes for `mara`; `mara-sync` and `mara-server` build in CI.

## Risks and open questions

- **Index note on encrypted targets:** it is the one note every device must sync first.
  It's small, but a design detail worth testing early.
- **Argon2id parameters:** must be fast enough on Android, for example 64 MiB and 3
  iterations; measure on a real phone in phase 2.
- **Account creation:** open registration or admin-created accounts? Proposal: the server
  admin creates accounts with a CLI command (`mara-server add-user`), with no open
  sign-up. That's simplest and safest for self-hosting, and a public sign-up toggle can
  come with hosting-as-a-service.
- **Plain-target folder mirroring** means renaming a folder on one device becomes a
  directory rename on the server; it needs care with concurrent renames. Fallback: plain
  targets also use the index note and a flat layout, with a readable export instead.

## Log

- 2026-11-20: drafted while the user was away; nothing built.
