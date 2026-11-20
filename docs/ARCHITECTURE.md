# Architecture

> How the parts fit together. Update when the structure changes, not for every feature.
> Keep it under ~150 lines and link to code paths.

## Overview

**Planned, no code yet.** A Tauri 2 client (Linux, Windows, Android) with a web UI renders
the freeform canvas. **`mara` is the core app**: a Rust core that owns the note file format
and saving/loading, plus the canvas UI. Everything else is an addition (ADR 0007): the
`sync` feature adds networking, auth and optional encryption (`mara-sync`), and a separate
server stores each user's blobs (`mara-server`), encrypted where the target is.

## Components

| Component | Path | Responsibility |
|-----------|------|----------------|
| Rust core (`mara`) | _TBD_ | Note file format (Yjs doc via yrs), saving and loading |
| Client app (Tauri, `mara`) | _TBD_ | Canvas UI; calls the core for all storage |
| Sync client (`mara-sync`, feature `sync`) | _TBD_ | Network, auth, encryption, keys; absent from `mara` (ADR 0007) |
| Sync server (`mara-server`) | _TBD_ | Stores and serves opaque encrypted blobs per user (self-hosted) |

## Data flow

- **`mara`:** edit on canvas → core applies it to the note's Yjs doc (yrs) → saved to local disk; loaded back on open.
- **`mara-sync` adds:** new Yjs updates → (if the target is encrypted) encrypted on the device →
  uploaded → other devices pull, decrypt, and merge the CRDT updates (ADR 0005).

## External dependencies and integrations

None chosen yet. Crypto library choice is pending; it must be well reviewed and AGPL-compatible.

## Invariants and gotchas

- On encrypted targets the host sees only ciphertext, including names and structure (ADR 0003); encryption is optional per target, keys come from the login password (ADR 0006).
- Each note file is self-contained.
- `mara-sync`: updates and snapshots for encrypted targets are encrypted before leaving the device; compaction happens client-side (ADR 0005).
