# Architecture

> How the parts fit together. Update when the structure changes, not for every feature.
> Keep it under ~150 lines and link to code paths.

## Overview

**Scaffolded (plan 0001); no features yet.** A Tauri 2 client (Linux, Windows, Android) with a web UI renders
the freeform canvas. **`mara` is the core app**: a Rust core that owns the note file format
and saving/loading, plus the canvas UI. Everything else is an addition (ADR 0007): the
`sync` feature adds networking, auth and optional encryption (`mara-sync`), and a separate
server stores each user's blobs (`mara-server`), encrypted where the target is.

## Components

| Component | Path | Responsibility |
|-----------|------|----------------|
| Rust core (`mara`) | `crates/mara-core` | Note file format (Yjs doc via yrs), saving and loading |
| Client app (Tauri, `mara` / `mara-sync`) | `app/` (`src-tauri/`, `src/`) | Canvas UI; calls the core for all storage. Feature `sync` + `tauri.sync.conf.json` make it `mara-sync` |
| Sync client (`mara-sync`, feature `sync`) | `crates/mara-sync` (stub) | Network, auth, encryption, keys; absent from `mara` (ADR 0007) |
| Sync server (`mara-server`) | `crates/mara-server` (stub) | Stores and serves opaque encrypted blobs per user (self-hosted) |

## Data flow

- **`mara`:** edit on canvas → core applies it to the note's Yjs doc (yrs) → saved to local disk; loaded back on open.
- **`mara-sync` adds:** new Yjs updates → (if the target is encrypted) encrypted on the device →
  uploaded → other devices pull, decrypt, and merge the CRDT updates (ADR 0005).

## External dependencies and integrations

- `yrs` 0.28 (MIT), Tauri 2.12 (MIT/Apache-2.0); UI: Vite 8, TypeScript 6, no framework.
- Tauri pulls in `tokio` (no `net` feature in `mara`). `scripts/check-boundary.sh` (`just boundary`, CI) fails if `mara` gains sync/network/crypto crates or tokio `net`.
- Crypto library choice is pending (sync plan); must be well reviewed and AGPL-compatible.

## Invariants and gotchas

- On encrypted targets the host sees only ciphertext, including names and structure (ADR 0003); encryption is optional per target, keys come from the login password (ADR 0006).
- Each note file is self-contained: one Yjs update, written atomically (temp file + rename) by `mara_core::Note::save`.
- The web view's CSP is `default-src 'self'`: the UI cannot reach the network either.
- `mara-sync`: updates and snapshots for encrypted targets are encrypted before leaving the device; compaction happens client-side (ADR 0005).
