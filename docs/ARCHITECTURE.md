# Architecture

> How the parts fit together. Update when the structure changes, not for every feature.
> Keep it under ~150 lines and link to code paths.

## Overview

**Planned, no code yet.** A Tauri 2 client (Linux, Windows, Android) with a web UI renders
the freeform canvas. A shared Rust core owns the note file format, client-side encryption,
and sync. An optional sync server stores each user's encrypted blobs in a per-user
directory and never sees plaintext.

## Components

| Component | Path | Responsibility |
|-----------|------|----------------|
| Rust core | _TBD_ | File format, encryption, key handling, sync/conflict logic |
| Client app (Tauri) | _TBD_ | Canvas UI; calls the core; no keys or plaintext storage in the UI |
| Sync client (feature `sync`) | _TBD_ | Network, auth, encryption; absent from the local build (ADR 0007) |
| Sync server | _TBD_ | Stores and serves opaque encrypted blobs per user (self-hosted) |

## Data flow

Edit on canvas → core applies the edit to the note's Yjs doc (yrs) → (if the target is encrypted) core encrypts → local disk →
(if sync is configured) upload of encrypted blobs to the host → other devices pull, decrypt, and
merge the CRDT updates (ADR 0005).

## External dependencies and integrations

None chosen yet. Crypto library choice is pending; it must be well reviewed and AGPL-compatible.

## Invariants and gotchas

- On encrypted targets the host sees only ciphertext, including names and structure (ADR 0003); encryption is optional per target, keys come from the login password (ADR 0006).
- Each note file is self-contained.
- Updates and snapshots are encrypted before leaving the core; compaction happens client-side (ADR 0005).
