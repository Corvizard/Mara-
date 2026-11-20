# Plan: Canvas v1 (text + ink on an infinite canvas, saved locally)

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-20
- builds: **mara** (core). Nothing here is sync-specific; mara-sync inherits it unchanged.

## Goal

The first usable Mara: create notes, place text anywhere, draw and erase, move, resize and
delete things, pan and zoom freely, undo/redo, with every change saved to disk
automatically. Close the app, reopen, and everything is where you left it.

## Out of scope (later plans)

Images, documents, video, calendars (each needs the embedded-media format decision);
folders and sub-directories; search; Android-specific touch tuning; sync.

## Context and constraints

- ADR 0005: a note is a Yjs doc. ADR 0007: keep `mara` minimal.
- Principles: efficient, minimal, simple UX. No toolbar clutter.
- cavnit (sibling) solved most canvas mechanics in vanilla JS + Yjs: item model, pan/zoom,
  drag/resize, SVG ink with whole-stroke erase. Reuse ideas and code, not its
  phone/wall split or media playback.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Item model | `cavnit/client/src/shared/schema.js` (`addItem`, `updateItem`, layering) | One `Y.Map` per item, z-order |
| Canvas | `cavnit/client/src/controller/canvas.js` (view, `toCanvas`, pointer handlers, wheel/pinch) | Pan/zoom, hit-testing, drag |
| Ink | `cavnit/client/src/controller/ink.js` (all) | Strokes as SVG paths, point thinning, erase |
| Core | `crates/mara-core/src/lib.rs` | Note format, save/load |
| KB | `~/AI_BASE/knowledge/browser-canvas-apps.md` | Drag/selection pitfalls |

## Key decision: where the live document lives (becomes ADR 0008)

**The UI holds the live Yjs doc (`yjs` npm package); Rust owns the file.** The UI sends
each Yjs update (a few bytes per edit) to Rust over Tauri IPC. Rust applies it to its own
`yrs` copy of the note and saves with a short debounce. Opening a note: Rust sends the
saved bytes, and the UI applies them.

- Why: drags and strokes stay entirely in the UI at 60 fps with no IPC round trip per
  pointer move; cavnit's Yjs code is reusable almost as-is; Yjs and yrs share a wire format.
- Rust keeping a full copy is what mara-sync will build on (it merges remote updates there).
- Rejected: Rust-only doc driven by UI commands. That means IPC on every pointer move and
  re-implementing cavnit's model, for no gain.

## Note model (inside each Yjs doc)

- `meta` (Map): `title`, `created`, `topZ`.
- `items` (Map of `Y.Map`): `{id, kind: "text", x, y, w, h, z, text}`. Text is a `Y.Text`
  so later merges are per character. New kinds plug in by `kind`.
- `strokes` (Array): `{id, points: [x,y,...], color, width}`, as in cavnit.

Files: `<app data dir>/notes/<id>.mara`, one per note (self-contained). The note list
reads titles from the files.

## UX (minimal)

- Sidebar (collapsible): list of notes plus "New". Rename by editing the title at the top.
- Canvas: **double-click empty space** creates a text box; click to select;
  drag to move; corner handle to resize; Delete removes.
- Tools: **Select / Draw / Erase**, keys `V`/`D`/`E`; small floating picker for pen colour
  and width. Space+drag or middle-drag pans; wheel/pinch zooms around the cursor.
- `Ctrl+Z` / `Ctrl+Shift+Z` undo/redo (Yjs `UndoManager`).
- Saving is invisible: no save button.

## Dependencies to approve

- npm: `yjs` (MIT; the doc library), `@tauri-apps/api` (already approved; for IPC).
- Rust: none new (`mara-core` becomes a dependency of `mara-app`).

## Steps

- [x] 1. `mara-core`: `Note::apply_update(&[u8])`, `Note::title()`, a `NoteStore` (list/create/open/save/delete in a directory); tests incl. a Yjs-produced update fixture to prove JS↔Rust compatibility.
- [x] 2. `mara-app` Rust: commands `list_notes`, `create_note`, `open_note` (bytes), `apply_update` (raw bytes), `delete_note`; debounced save; flush on window close.
- [x] 3. UI `src/doc.ts`: open a note into a `Y.Doc`, stream updates to Rust, `UndoManager`.
- [x] 4. UI `src/canvas.ts`: infinite pan/zoom, items render, select/drag/resize/delete (adapted from cavnit).
- [x] 5. UI `src/text.ts`: text items bound to `Y.Text` (plain `contenteditable`, no rich text yet).
- [x] 6. UI `src/ink.ts`: draw/erase (adapted from cavnit).
- [x] 7. UI `src/sidebar.ts` + tool keys; minimal CSS, light/dark.
- [x] 8. ADR 0008; update ARCHITECTURE, AGENTS §1, STATUS.

## Verification

- Rust tests: store round-trip; apply-update; Yjs fixture decodes in yrs.
- `just check` and the boundary check pass.
- Manual run: create note → text + strokes → move/resize/erase → undo/redo → quit →
  reopen: identical. Kill the process mid-edit: at most the last debounce window is lost.
- Record `mara` release size after `yjs` and `yrs` are linked in.

## Risks and open questions

- `contenteditable` ↔ `Y.Text` binding: keep it simple (diff on input). If it gets fiddly,
  plain `<textarea>` items are the fallback for v1.
- Infinite canvas with many items: fine for v1; viewport culling later if needed.
- Note IDs vs. human file names: random IDs avoid rename/collision issues; the folders plan
  may revisit this.

## Log

- 2026-11-20: drafted.
- 2026-11-20: executed. Deviations: text items are `<textarea>` (the planned fallback), width-only with height following content; empty text boxes are dropped on blur; `tsconfig` target raised to ES2022; notes dir is `<data dir>/mara/notes` shared by all builds (per-app-ID dirs would split mara and mara-sync).
- Bug found by UI test and fixed: Yjs UndoManager merged distinct actions made within 500 ms (a create + edit + draw + erase became one undo step). Each finished action now closes its step (`endStep()`).
- Verified: 8 core tests; Playwright UI run (24 checks, Chromium, stand-in for Rust; script kept outside the repo, since adding Playwright needs approval); real app on KDE/WebKitGTK: startup creates a note, an edit travels over raw IPC and is saved to disk (decoded with yjs). `mara` release: 6.0 MB (was 5.4 MB); UI bundle 94 KB JS (29 KB gzip).
