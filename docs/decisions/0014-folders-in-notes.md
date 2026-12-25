# 0014: Folders live in each note; the note list uses a validated cache

- Date: 2026-11-28
- Status: accepted
- Decided by: user, with agent (plan 0010)
- Affects: **mara** and **mara-sync**. `crates/mara-core/src/store.rs`, `lib.rs`
  (`Note::folder`), `app/src-tauri/src/notes.rs`, `app/src/sidebar.ts`. Supersedes plan
  0004's "folder tree" row: no directories and no index note.

## Context

Users want folders. Plan 0004 assumed real directories on plain sync targets and a
per-user encrypted **index note** on encrypted ones, so the server couldn't see folder
names. Separately, the note list loaded every note file on every refresh to read titles:
44 ms for 200 notes in a release build, growing with notes and edit history.

## Decision

- **A note's folder is `meta.folder`** in its own Yjs document, next to `meta.title`.
  Absent means the top level. There is one level of folders. Names are 1–64 characters
  and can't contain `/`, which stays free for nesting later, or control characters.
- Note files stay flat (`<id>.mara`). Moving a note is one edit inside it. The open note
  is moved through the UI's document, like its title; other notes through
  `NoteStore::set_folder`.
- **Empty folders** are kept locally in `folders.txt` and reach other devices once a note
  is in them.
- **`index.tsv`** next to the notes caches `{size, mtime, edited, folder, title}` per note.
  An entry is used only while the file's size and mtime match, so changes from elsewhere
  get picked up. `edited` is set when an edit is saved, local or synced (`mark_edited`),
  never by compaction. Without an entry it falls back to the file's mtime. The cache is
  written atomically and rebuilt if deleted. Tab-separated text keeps `mara-core` free
  of a serialization dependency.

## Alternatives considered

- *Directories plus an encrypted index note (plan 0004):* paths readable in a file
  manager, but the files are named by random IDs anyway. It needs a path-aware sync
  engine, directory mirroring on plain servers, and a second synced document that can
  disagree with the notes.
- *A synced folder list (so empty folders sync):* brings back the index note for one small
  benefit.
- *Sorting by file mtime:* opening a note can compact its file (ADR 0009), so a note you
  only looked at would jump to the top.

## Consequences

- Sync needs no change. On an encrypted server the folder is encrypted with the note, so
  folder names and structure stay hidden (ADR 0003).
- Concurrent moves of one note on two devices: the last write wins, as for titles.
- Renaming a folder edits every note in it (one small update each).
- Listing reads only changed notes: 0.36 ms for 200 notes, against 44 ms before
  (`store.rs` `bench_list`).
- Two app instances (mara and mara-sync on one desktop) may overwrite each other's cache
  writes. That's harmless, because entries are validated against the files.

## Amendment 2026-12-24 (plan 0031)

Folder order (last edited, name, or the user's own order) and folder colours are kept per
device in the webview's localStorage (`app/src/folders.ts`), as the user chose: syncing them
would need the index note this ADR avoids. The default order is last edited (it was A–Z).

## Amendment 2026-12-25 (plan 0031, step 6)

The order of the notes in each folder has the same three choices, separate from the folders'
and also per device: `noteOrder` in `folders.ts` lists note IDs. Notes not in it (new, or
arrived by sync) come first. The default stays last edited.
