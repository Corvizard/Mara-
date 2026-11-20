# Architecture

> How the parts fit together. Update when the structure changes, not for every feature.
> Keep it under ~150 lines and link to code paths.

## Overview

**Canvas v1 (plan 0002): text, ink, pan/zoom, autosave.** A Tauri 2 client (Linux, Windows, Android) with a web UI renders
the freeform canvas. **`mara` is the core app**: a Rust core that owns the note file format
and saving/loading, plus the canvas UI. Everything else is an addition (ADR 0007): the
`sync` feature adds networking, auth and optional encryption (`mara-sync`), and a separate
server stores each user's blobs (`mara-server`), encrypted where the target is.

## Components

| Component | Path | Responsibility |
|-----------|------|----------------|
| Rust core (`mara`) | `crates/mara-core` (`lib.rs` Note, `store.rs` NoteStore) | Note file format (Yjs doc via yrs), saving and loading, notes directory |
| App shell (Rust) | `app/src-tauri/src/` (`notes.rs`: commands + autosave) | Holds the open note's yrs copy; saves it. Feature `sync` + `tauri.sync.conf.json` make it `mara-sync` |
| Canvas UI | `app/src/` (`doc.ts`, `canvas.ts`, `text.ts`, `ink.ts`, `sidebar.ts`, `tools.ts`, `main.ts`) | Live Yjs doc, rendering, input; plain TS, no framework |
| Sync client (`mara-sync`, feature `sync`) | `crates/mara-sync` (stub) | Network, auth, encryption, keys; absent from `mara` (ADR 0007) |
| Sync server (`mara-server`) | `crates/mara-server` (stub) | Stores and serves opaque encrypted blobs per user (self-hosted) |

## Data flow

- **`mara`:** edit on canvas → UI's Yjs doc → update bytes over IPC (`apply_update`) → Rust's yrs copy → saved after a 500 ms pause (ADR 0008). Opening returns the saved bytes.
- **`mara-sync` adds:** new Yjs updates → (if the target is encrypted) encrypted on the device →
  uploaded → other devices pull, decrypt, and merge the CRDT updates (ADR 0005).

## External dependencies and integrations

- `yrs` 0.28 (MIT), Tauri 2.12 (MIT/Apache-2.0); UI: `yjs` 13.6, `@tauri-apps/api` 2.12, Vite 8, TypeScript 6, no framework.
- Tauri pulls in `tokio` (no `net` feature in `mara`). `scripts/check-boundary.sh` (`just boundary`, CI) fails if `mara` gains sync/network/crypto crates or tokio `net`.
- Crypto library choice is pending (sync plan); must be well reviewed and AGPL-compatible.

## Invariants and gotchas

- On encrypted targets the host sees only ciphertext, including names and structure (ADR 0003); encryption is optional per target, keys come from the login password (ADR 0006).
- Notes live in `<data dir>/mara/notes/<id>.mara` for every build (not per-app-ID dirs). IDs are lowercase alphanumerics only (path-safe).
- Undo is per action: finished actions call `NoteDoc.endStep()`; only typing groups (Yjs captures 500 ms).
- Each note file is self-contained: one Yjs update, written atomically (temp file + rename) by `mara_core::Note::save`.
- The web view's CSP is `default-src 'self'`: the UI cannot reach the network either.
- `mara-sync`: updates and snapshots for encrypted targets are encrypted before leaving the device; compaction happens client-side (ADR 0005).
