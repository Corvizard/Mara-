# 0008: The UI holds the live Yjs doc; Rust owns the file

- Date: 2026-11-20
- Status: accepted
- Decided by: user, approving plan 0002
- Affects: `app/src/doc.ts`, `app/src-tauri/src/notes.rs`, `crates/mara-core`

## Context

Canvas interaction (drags, strokes) must stay smooth. Notes are Yjs docs (ADR 0005), and
Rust must own storage, and later sync (ADR 0007).

## Decision

The UI keeps the open note as a `yjs` `Y.Doc`. Each local change produces a Yjs update,
which the UI sends to Rust as a raw IPC body (`apply_update`, `note-id` header), in order.
Rust applies it to its own `yrs` copy and saves after a 500 ms pause (at most 5 s during
continuous edits), on note switch, and on exit. Opening a note: Rust returns the saved
bytes. Drags and resizes write once, on release; strokes once, on pen-up.

## Alternatives considered

- Rust-only doc driven by UI commands: IPC on every pointer move and a re-implemented
  model, for no gain.
- UI-only with periodic full saves: no Rust copy for sync to build on, and larger writes.

## Consequences

- Two CRDT implementations (yjs, yrs) must stay wire-compatible: `mara-core` has a test
  that loads a note written by `yjs` (`tests/fixtures/yjs-note.bin`).
- mara-sync merges remote updates into the Rust copy and forwards them to the UI.
- Undo is per action: each finished action calls `NoteDoc.endStep()`; only typing groups.
- Notes live in `<data dir>/mara/notes` for every build, not the per-app-ID dir, so they
  carry over between mara and mara-sync.
