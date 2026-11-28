# Plan: note list and folders

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-28

## Goal

The sidebar becomes a fast, organized note list:

1. **Fast:** listing notes doesn't load every note file.
2. **Sorted by last edited.**
3. **Search** by title.
4. **Window title** shows the open note's title ("Groceries — Mara").
5. **Folders:** create, rename, delete, move notes between them, collapse them. They sync,
   and stay hidden from an encrypted server.

This is item 1 of the desktop roadmap the user set on 2026-11-28 (STATUS "Next up").

## Context and constraints

- Builds: **mara** (store, sidebar) and **mara-sync** (folders must sync; no server or
  protocol change).
- Today `NoteStore::list` (`crates/mara-core/src/store.rs`) runs `Note::load` on every file,
  blobs included, to read titles, and does it on every sidebar refresh. Notes are ordered
  by creation (ID).
- File mtime is no proxy for "edited": opening a note can compact its file (ADR 0009,
  `file.rs` `COMPACT_UPDATES`), which rewrites it.
- An encrypted server must not see folder names or structure (ADR 0003).
- The capability is `core:default` only; setting the window title needs
  `core:window:allow-set-title`.
- Design principles: minimal, efficient, no over-engineering.

## Prior art

- Plan 0004's table: folders as real directories on plain targets, plus an encrypted
  **index note** on encrypted ones. Plan 0006: the index note is no longer needed to map
  IDs (the first record carries the local ID). It was still expected to arrive with
  folders. This plan proposes replacing both (see Approach, Folders).
- KB: no match (`just kb-search note list cache folders`).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Store | `crates/mara-core/src/store.rs` (`list`, `create`), `lib.rs` (`Note::title`) | Listing, titles |
| Commands | `app/src-tauri/src/notes.rs` (`list_notes`, `create_note`, append paths) | Where edits are recorded |
| Sync | `crates/mara-sync/src/engine.rs` (`DirLocal::append_remote`) | Remote edits count as edits |
| Sidebar | `app/src/sidebar.ts`, `app/src/main.ts`, `app/index.html`, `app/src/styles.css` | UI |
| Tests | `crates/mara-core` unit tests, `app/tests/ui.test.mjs` | |

## Approach

**Folders live in each note, not on disk (proposed; ADR 0014).** The note's own `meta`
gains `folder` (a name, or absent for top level). Consequences:

- Sync needs nothing new. The folder travels inside the note, so on an encrypted server it
  is encrypted like the title. There is no index note and no second source of truth.
- Moving a note is one edit in that note, and concurrent moves merge (last writer wins).
- Renaming a folder edits each note in it.
- Note files keep their flat `<id>.mara` layout, so nothing on disk moves.
- Alternative (plan 0004): real directories. That gives readable paths in a file manager,
  but the files are named by random IDs anyway, and it needs a path-aware sync engine,
  directory mirroring on plain servers, and the index note on encrypted ones. That's much
  more code for little gain.
- **Empty folders** can't live in a note, so they live in a small `folders.json` next to the
  notes. They are local-only until a note is moved in (see question 2).

**Fast list: a rebuildable cache, `index.json`, next to the notes.** Each note gets `{title,
folder, edited, size, mtime}`. An entry is trusted only while the file's size and mtime
still match, so after a change from outside (sync, another app instance, a copied file)
it's re-read once. `edited` is set when an edit is appended, local (`apply_update`) or
remote (`append_remote`), never on compaction. Without a cache entry it falls back to the
file's mtime. Writes are atomic. If the cache is deleted, the next list rebuilds it.

**UI:**
- A search box at the top of the sidebar filters titles as you type, and folder names
  too.
- Folders are collapsible rows above their notes; collapsed state is remembered locally.
- "+ New note" creates the note in the selected folder; "New folder" sits next to it.
- Moving a note: drag it onto a folder (desktop), or "Move to…" in its menu (touch).
- Folders are renamed in place and deleted with the same two-step confirm as notes. Deleting
  a folder moves its notes to the top level and never deletes notes.
- The window title follows the open note.

## Steps

- [x] 1. ADR 0014 (folders in note meta; index cache). `mara-core`: `NoteInfo` gains
      `folder`, `edited`. `store.rs`: `index.json` cache with validation, `list` sorted by
      `edited`, `mark_edited`, `set_folder`, folder list including empty ones. Unit
      tests: cache hit without loading, invalidation on outside change, rebuild after
      deletion, sorting, compaction doesn't count as an edit.
- [x] 2. `notes.rs` + `engine.rs`: record `edited` on local and remote appends; commands
      `move_note`, `list_folders`, `create_folder`, `rename_folder`, `delete_folder`;
      `list_notes` returns `folder` and `edited`.
- [x] 3. Sidebar UI: search, folder rows, move (drag and menu), rename and delete;
      `index.html`, `styles.css`. Window title, plus the `core:window:allow-set-title`
      capability.
- [x] 4. Tests: UI tests (search, create and collapse a folder, move by drag and menu,
      delete a folder keeps its notes, sort after an edit). A mara-sync two-device test:
      a folder move syncs, and on an encrypted server no folder name is visible.
- [x] 5. Real webview check (`scripts/dev/wk-eval.mjs`). Docs: ARCHITECTURE, plan 0004
      note (superseded row), STATUS.

## Verification

`just check`, including the new tests. A timing check: listing 200 notes with images,
before and after. Expectation (*hypothesis*): it drops from loading every file to a few
`stat` calls. Then the real-app run.

## Risks and open questions

1. **Folder nesting:** one level (Work, Home) or nested (Work › Projects)? A folder name
   with `/` would allow nesting later without a format change. *Recommended: one level now.*
2. **Empty folders** are local-only (`folders.json`) until they hold a note, so on a
   second device an empty folder appears only once something is in it. *Recommended:
   accept.* The alternative is a synced folder list, which brings back an index note.
3. Search is by title (and folder name) only. Searching note text would mean loading or
   indexing every note's contents, so it's a later feature.
4. Two app instances (mara and mara-sync) writing `index.json` at once: last writer wins.
   That's harmless because entries are validated against the file.

## Log

- 2026-11-28: drafted. Waiting for approval (`planning.plan_needs_approval`).
- 2026-11-28: approved ("go"), recommended answers: one folder level; empty folders local-only until they hold a note; search by title and folder name only.
- 2026-11-28: done.
  - Deviation: the cache is `index.tsv`, not JSON, because `mara-core` has no serde and a
    tab-separated file needs no new dependency. `create(title)` stays; `create_in(title,
    folder)` was added.
  - Timing (`store.rs` `bench_list`, release, 200 notes with 300 edits each): **44 ms →
    0.36 ms** per list. Correction: `Note::load` never read image bytes, so the old cost was
    replaying histories, not loading images.
  - Bugs found by the new tests and fixed:
    - (a) `getCurrentWindow()` throws synchronously outside Tauri, which aborted opening a
      note. Now guarded.
    - (b) After moving the open note, the list reloaded before Rust had the change: a stale
      folder, and drops treated as no-ops. Now awaits `NoteDoc.flushed()`.
    - (c) Collapsing redrew the list, so a double-click never reached the folder name and
      rename failed. Now toggles in place.
  - Real webview (`scripts/dev/wk-eval.mjs`): create folder, + note in folder, menu move
    (closed and open note), rename (double-click), delete (notes kept), the `set_title`
    permission, and `index.tsv` on disk all checked.
  - Two-device tests: folder moves sync; the name is visible on a plain server and hidden
    on an encrypted one.
