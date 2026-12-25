# Plan: paste and drop on Linux, folder order, touch selection, duplicate notes

- status: done (awaiting the user's own test)
- owner: claude-opus-5-6 · created: 2026-12-24
- Builds: **mara** and **mara-sync** (shared UI and shell). `mara-server` unchanged.

## Goal

The user's change requests of 2026-12-24:
1. Images can't be pasted. 2. A dropped image replaced the whole app. 3. Folder order can't
be understood or changed. 4. Phones: no selecting several boxes, no copy/paste into another
note. 5. No duplicating a note. 6. Better folder organization. 7. Other improvements.

## Context and constraints

- **Paste, cause (measured 2026-12-24).** The user runs the AppImage, which bundles Ubuntu
  22.04's WebKitGTK **2.50.4**. Same test program in a headless KWin, pasting on a page:

  | On the clipboard | 2.50.4 (AppImage) | 2.54.5 (Arch) |
  |---|---|---|
  | `image/png` | `files=0`, no types | `files=1` |
  | `image/png` + `text/html` (browser "Copy image") | `files=0`, html only | `files=1` |
  | `text/uri-list` (file copied in a file manager) | `files=0` | `files=0` |

  So `images.ts` is right, but the webview gives it nothing. WebKit bug 325114.
- **Drop.** WebKitGTK withholds dropped files too (WebKit bugs 323277, 320301; open), then
  opens the file as the page. Losing the app is **fixed** (page refuses stray drops,
  `lib.rs` blocks `file:` navigation). Placing the dropped image still needs step 2.
- Folders sort A–Z ignoring case (`store.rs` `folders`), notes by last edit. ADR 0014: one
  level, no index note; `/` in names is reserved for nesting.
- Touch: one finger on empty canvas pans, so the mouse's box select has no equivalent
  (`canvas.ts` `pointerdown`); copy, paste and duplicate exist only as Ctrl keys.

## Prior art

KB: `tauri-2-apps.md` "HTML5 file drops need `dragDropEnabled: false`" (it stays false, or
dragging notes onto folders breaks on Windows).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Paste | `app/src/images.ts` (paste handler), `app/src/clipboard.ts` (`initClipboard`) | JS side |
| Shell | `app/src-tauri/src/lib.rs` (`handlers`, `setup`), new `native_media.rs` | native side |
| Touch | `app/src/canvas.ts` (`pointerdown`, "selection"), `app/index.html` `#tools` | step 3 |
| List | `app/src/sidebar.ts`, `crates/mara-core/src/store.rs` (`folders`, `create_in`) | steps 4–5 |

## Approach

- **Native clipboard and drop, Linux only.** When a paste brings no files, ask Rust for the
  clipboard's image, or the image/video/audio files it names, through GTK. Drops the same
  way: GTK's `drag-data-received` gives the paths and the page's `drop` gives the position.
  Rust only reads on an actual paste or drop, never a path the page supplies.
  Needs `gtk` 0.18 as a direct dependency; Tauri already compiles it, so no added weight.
  Rejected: a newer CI image (2.54.5 still withholds files, and raises the glibc minimum);
  a clipboard plugin (more code, no file lists).
- **Watch out:** copying only an image box in Mara puts "" on the system clipboard, and an
  unreadable image also reads as "", so a later screenshot would paste the old box. The
  native check must tell the two apart.
- **Touch selection:** long-press an item to start selecting; taps then add or remove items;
  Done, or a tap on empty canvas, ends it. A selection shows Copy, Duplicate and Delete.
  After a copy, a Paste button stays until used or dismissed, also in another note.
- **Note row menu:** one ⋯ replaces the ⇄ and × buttons: Duplicate, Move to…, Delete.
  Duplicate copies the note file under a new ID, titled "<title> copy", in the same folder.
- **Folder order:** a sort choice: Last edited, Name, or My order (dragging a folder row,
  or Move up/down on touch, switches to it). Kept per device.

## Steps

- [x] 0. Dropped files never replace the app (`main.ts`, `canvas.ts`, `lib.rs`, UI test).
- [x] 1. Paste through GTK (`native_media.rs`, `lib.rs`, `images.ts`, `clipboard.ts`).
- [x] 2. Drop through GTK (same files, `canvas.ts` drop handler).
- [x] 3. Touch selection and Copy / Duplicate / Paste buttons (`canvas.ts`, `clipboard.ts`,
      `index.html`, `styles.css`).
- [x] 4. Duplicate a note; ⋯ row menu (`store.rs`, `notes.rs`, `sidebar.ts`). Rust test.
- [x] 5. Folder order (`sidebar.ts`; ADR 0014 amended). Folder colours; no nesting (user, Q2).
- [x] 6. Note order (user, 2026-12-25: "note ordering still doesn't work"; step 5 covered
      folders only). The same three choices for notes, drag, Move up/down; the list re-sorts
      on every edit (`folders.ts`, `sidebar.ts`, `main.ts`, `notes.rs`). UI tests.

## Verification

`just check` after each step. Step 1: the four clipboard cases above in the real app built
against both WebKit versions (headless KWin with its own clipboard and `MARA_DATA_DIR`),
then the user on the AppImage. Step 2: the user drags from their file manager (no input
tool here). Step 3: Android emulator.

## Decisions (user, 2026-12-24)

- Q1: `gtk` as a direct Linux dependency: yes. Dropping media must work.
- Q2: no nested folders; colour-coded folders instead.
- Q3: folder order per device: yes (colours too).

## Other improvements found (not in this plan)

- Deleting a note has no undo or trash (`store.rs` `delete`), only a two-click confirm.
- Search covers titles and folder names, not the text in notes (`sidebar.ts` `render`).
- On phones the keyboard covers the bottom toolbar (STATUS 2026-12-15 (c)).

## Log

- 2026-12-24: drafted; step 0 done. The `file:` navigation block compiles but has not been
  exercised in the real app.
- 2026-12-24: approved and built. Changes from the draft:
  - A drop anywhere in the window lands on the canvas (centred when it's beside it).
  - The × stays in rows; ⋯ replaces only ⇄ (right-click or a long press opens it too).
  - **Lost drops:** WebKit asks only `dragenter` when a drag crosses into another element,
    so a page that answers just `dragover` can lose the drop, and WebKit then opens the
    file. Both are answered now. A plain WebKitGTK window showed the same loss.
  - Copying a box without text puts harmless HTML on the clipboard, so an older screenshot
    there isn't what Ctrl+V pastes.
- Verified in the real app in headless KWin with its own clipboard and synthetic input, on
  WebKitGTK 2.54.5 and the AppImage's 2.50.4: drops, pasted screenshot, own image copy, a
  text file refused with a message, `file:` navigation blocked. 12 of 12 drops at varied
  spots (2.54.5). Android emulator, real touch: hold, tap, group drag, copy, paste into
  another note, row menu. Not verified: a real file manager; Windows; the user's phone.
