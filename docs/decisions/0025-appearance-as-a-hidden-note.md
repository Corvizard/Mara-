# 0025: The shared look travels as a hidden note

- Date: 2026-12-07
- Status: accepted
- Decided by: agent with user approval (plan 0025; the user asked that customization sync
  across devices, switchable per device)
- Affects: `app/src-tauri/src/appearance.rs`, `app/src/sync/appearance.ts`,
  `app/src-tauri/src/notes.rs` (`APPEARANCE`, `HIDDEN`), `app/src/theme.ts` hooks

## Context

The look (theme, colours, up to four backdrop pictures and their placement) lives per
device: `localStorage` `mara.theme` plus pictures in IndexedDB (plan 0024). Mara Sync users
want it the same on all their devices. On an encrypted account the host must not see it
(ADR 0003); it must also reach nearby devices (ADR 0022).

## Decision

The look is stored in a reserved note, id `appearance` (real note IDs are hex, so none can
be called that). The theme is a JSON string in the note's `appearance` map, and each
picture is a blob kept by an `items` entry naming it, since compaction keeps only
referenced blobs. It syncs like any note, encrypted the same way, through the server and
between nearby devices. `list_notes` hides it in both builds, which share the notes folder.

Per device, off by default: Appearance → "Same look on all my devices" (Mara Sync only).
While on, changes made here are shared and changes from elsewhere are used here. Turning
it on where the looks differ asks which wins. Locally the pictures stay in the picture
store; the sync module maps local picture ids to blob IDs.

## Alternatives considered

- A server endpoint for per-account settings: new protocol, a separate encryption path,
  and no nearby sync.
- Rust owning the theme in both builds: moves UI-only data across IPC for every change,
  and the local build would carry sync-shaped code.

## Consequences

- No server or protocol change; storage counts toward the account like a note's pictures.
- A Mara Sync older than v0.3.10 lists the note as an empty "Untitled" until updated.
- Last writer wins for the whole theme (one map key). That's fine for a setting that
  changes rarely.
- The note only exists once some device turns sharing on.
