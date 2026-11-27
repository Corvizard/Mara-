# 0010: Sync protocol: record logs and blobs, pull then push

- Date: 2026-11-20
- Status: accepted
- Decided by: user, approving plans 0004 (design) and 0005 (phase 1)
- Affects: `crates/mara-server`, `crates/mara-sync`, `app/src-tauri/src/sync.rs`, `app/src/sync/`

## Context

Notes are Yjs docs stored as append-only containers (ADR 0005, 0009). Devices must stay
in step through a self-hosted server that, on encrypted targets (phase 2), can't read
anything.

## Decision

- **Server stores, never merges:** per user, per note, an append-only log of opaque
  records (deduplicated by SHA-256), plus a blob store checked against each blob's hash. A
  `deleted` marker is cleared by any later push (an edit beats an older delete).
- **Login:** `auth = HKDF(Argon2id(password, salt), "mara/auth")`; the server stores
  `SHA-256(auth)` and returns fake salts for unknown users. Session tokens live in memory;
  clients log in again on 401.
- **HTTP API v1:** `GET /v1/salt/{user}`, `POST /v1/login`, `GET /v1/notes`,
  `GET|POST /v1/notes/{id}/records?after=N` (frames: `u32 LE len · bytes`),
  `DELETE /v1/notes/{id}`, `HEAD|GET|PUT /v1/blobs/{sha256}`.
- **Client pass, per note:** pull records after the last pulled index and append them
  locally (live into the open note via the app); fetch missing images; then push images
  first, then local records written since the last push. The push position is a byte
  offset tied to the file's *generation* (container record kind 3); a rewrite (compaction)
  makes the client resend everything, which the server deduplicates.
- **Not pulling our own records back:** the push reply carries `accepted`; the client
  skips ahead only when `count == pulled + accepted`, which proves nobody else pushed in
  between.
- **Triggers:** every 15 s, 2 s after a local edit, on focus, on "Sync now".

## Alternatives considered

- Server-side merging (server runs yrs): impossible for encrypted targets; more code.
- Whole-file upload per note: large transfers, and conflicts between devices.
- WebSockets now: unnecessary for one person's devices; comes with collaboration.

## Consequences

- Phase 2 encrypts record and blob bodies without changing the protocol's shape.
- The server's logs only grow; phase 3 adds client-uploaded snapshots that replace them.
  Done 2026-11-27: ADR 0013 (compaction).
- Pulling a fresh note sends nothing back; repeated passes with no changes move nothing
  (tested).
- On Android, `mara-sync` can't be built yet: the generated Android project is tied to one
  app ID (`org.mara.app`). Packaging both variants for Android needs a decision.
