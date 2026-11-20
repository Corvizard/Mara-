# 0009: Notes are append-only containers; images live inside them

- Date: 2026-11-20
- Status: accepted
- Decided by: user, approving plan 0003
- Affects: `crates/mara-core/src/{container,file}.rs`, `app/src-tauri/src/notes.rs`, `app/src/canvas.ts`

## Context

A note was one Yjs update, rewritten in full on every save. Images would have made every
keystroke rewrite megabytes, and both the UI and Rust would hold every image twice.

## Decision

A note file is `"MARA"` · version (u8), then records `kind (u8) · length (u32 LE) · body`:
kind 1 = Yjs update, kind 2 = blob (`SHA-256 · bytes`). Saving appends update records;
images are appended once each (deduplicated by hash). Loading replays updates and only
indexes blobs. Image items in the doc hold `blob` (hex SHA-256), never bytes. Rust serves
blobs at `mara://localhost/<note>/<blob>` (`http://mara.localhost/…` on Windows/Android).
Compaction on open (over 500 update records, or over 25% unreferenced image bytes)
rewrites atomically. A torn tail from a crash mid-append is ignored and truncated. Legacy
raw-Yjs files are converted on open.

## Alternatives considered

- Image bytes inside the Yjs doc: full rewrites, double memory.
- SQLite per note: mature, but C code and about 1 MB more binary for what roughly 300
  lines of Rust do.
- Folder per note: not a single self-contained file.

## Consequences

- Typing in a note with a 5 MB image grows the file by bytes (tested).
- Sync (plan 0004) moves the same units: small update records now, blobs by hash on demand.
- `convertFileSrc` percent-encodes the path, so the handler must decode `%2F` (tested).
- Unknown record kinds are skipped, so newer files stay partly readable by older builds.
