# Plan: canvas editing and shortcuts

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-28

## Goal

Roadmap item 2 (STATUS "Next up"), with the user's choices of 2026-11-28:

1. **Multi-select.** With the mouse, dragging on empty canvas draws a selection box. Shift+click
   adds or removes an item. Ctrl+A selects everything. **Drawings (ink strokes) are
   selectable** like text and images.
2. A selection **moves, deletes, nudges** (arrow keys; Shift for 10) and undoes as one step.
3. **Copy, cut, paste, duplicate** (Ctrl+C/X/V/D) within and between notes, images and
   drawings included. Copied text also goes to the system clipboard as plain text, and
   pasting plain text from another app makes a text box.
4. **Zoom keys** Ctrl+= / Ctrl+- / Ctrl+0, and a zoom percentage in the toolbar (click it for
   100%).
5. **Note shortcuts:** Ctrl+N (new note, in the open note's folder), Ctrl+\ (show/hide the
   note list), Ctrl+F (search notes).
6. **Empty-canvas hint** on a note with nothing in it.

## Context and constraints

- Builds: **mara** and **mara-sync** (shared UI). No Rust or format change: items and
  strokes keep their shapes.
- Today: `selected: string | null` (`canvas.ts`), and drag on empty canvas pans. Strokes are
  plain objects `{id, points, color, width}` in `NoteDoc.strokes` (a Y.Array), drawn as SVG
  by `ink.ts` and only erasable.
- `canvas.ts` is ~690 lines. Selection, box-select and clipboard go into a new
  `selection.ts` rather than growing it.
- Every finished action ends its own undo step (`NoteDoc.endStep()`, AGENTS.md §10).
- Touch is unchanged: one finger pans, two fingers pinch or twist. Multi-select on touch
  is out of scope (a later long-press, see question 2).
- No new dependencies. The clipboard uses the DOM `copy`/`cut`/`paste` events, which need
  no permission and no Tauri clipboard plugin.

## Prior art

- KB `web-ui-gotchas.md` (redraws during a gesture break the gesture: move by transforms,
  commit at the end). Otherwise no match (`just kb-search clipboard paste multi select`).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Canvas | `app/src/canvas.ts` ("pointers", "keyboard", `select`, `render`, `endGesture`) | Gestures, selection |
| Ink | `app/src/ink.ts` (`render`, `nearStroke`) | Stroke hit tests, moving strokes |
| Doc | `app/src/doc.ts` (`items`, `strokes`, `blobUrl`, `addBlob`) | Data and images |
| Keys | `app/src/main.ts` (keydown handler) | Shortcuts |
| UI | `app/index.html`, `app/src/styles.css` | Box, zoom %, hint |
| Tests | `app/tests/ui.test.mjs` | |

## Approach

- **Selection** is a set of `item:<id>` and `stroke:<id>` keys, in `selection.ts`. Items get
  the existing `.selected` outline; selected strokes get an accent glow. With more than one
  element selected, a dashed box surrounds them. Resize and rotate handles show only for a
  single item.
- **Hit test for strokes:** with the Select tool, a click on no item tests strokes with
  `nearStroke` (a radius of 6 px on screen), topmost first.
- **Box select** (mouse only): it takes items whose box intersects it, and strokes with
  any point inside it. Shift keeps the earlier selection.
- **Moving many:** while dragging, items move by `left`/`top` and strokes by an SVG
  `transform`. On release, one transaction writes item x/y and replaces each stroke with
  its points shifted. That's one undo step, and it syncs as one update.
- **Nudge:** each arrow press moves the selection, and the undo step ends on key release,
  so holding an arrow is one undo step.
- **Clipboard:** `copy`/`cut` write a Mara snapshot to memory: items with their text, and
  image **bytes read at copy time** (the source note may be closed by paste time), plus
  strokes. The plain text of text boxes goes to `clipboardData`. `paste`: if the
  clipboard's plain text equals the snapshot's, the snapshot is pasted. Otherwise plain
  text becomes a text box, and images keep today's behavior.
  - Pasting into the same note offsets the copy by 16 units each time; into another
    note, it centers in view.
  - Images in another note go through `addBlob`; in the same note the blob ID is reused.
  - Pasted items get new IDs and z on top. They're clamped to the page if the note has
    one, and the pasted elements become the selection.
- **Duplicate** (Ctrl+D) is copy plus paste in place, without touching the clipboard.
- **Zoom:** steps ×1.25 around the view center, limited to 10–800% as pinch is today. The
  toolbar shows `100%`, and clicking it resets to 100% around the center.
- **Hint:** an overlay in `#surface` on a note with no items and no strokes: "Double-click
  to write · D to draw · paste or drop an image" (touch: "Double-tap to write…"). It
  can't be clicked.

## Steps

- [x] 1. `selection.ts` + `canvas.ts`: a selection set, Shift+click, box select (empty drag
      selects; pan moves to Space/middle-drag/scroll), select all, a group outline,
      handles only for a single item, delete of a selection.
- [x] 2. `ink.ts`: stroke hit test, stroke highlight, move preview and commit; strokes join
      group moves and nudges.
- [x] 3. Clipboard: copy, cut, paste (Mara snapshot, plain text in and out, images across
      notes) and Ctrl+D.
- [x] 4. `main.ts`: zoom keys and the toolbar %, Ctrl+N, Ctrl+\, Ctrl+F; empty-canvas
      hint.
- [x] 5. UI tests for each of the above (box select, Shift+click, group move as one undo,
      stroke select/move, copy/paste across notes with an image, plain-text paste,
      duplicate, nudge undo, zoom keys and %, shortcuts, hint). Real webview check
      (clipboard events in WebKitGTK). Docs: ARCHITECTURE, STATUS.

## Verification

`just check` with the new UI tests. A real-webview run through `scripts/dev/wk-eval.mjs`:
WebKitGTK's clipboard events are the part the Chromium stand-in can't prove. Then a manual
try by the user (`just run`).

## Risks and open questions

1. **The pan habit changes on desktop:** empty drag now selects. Pan stays on the scroll
   wheel or trackpad, Space+drag and middle-drag, and the Select tool's title will say so.
   (User decision 2026-11-28.)
2. **No multi-select on touch yet.** A later long-press could start a box. Single-item
   select, move and delete on touch stay as today.
3. Pasting into another app gives plain text only; images and drawings stay inside Mara.
   Images keep pasting *into* Mara from other apps as today.
4. WebKitGTK and custom clipboard types: avoided by matching on plain text (*hypothesis*
   that this is reliable; checked in step 5).

## Log

- 2026-11-28: drafted with the user's choices (drag selects; drawings selectable; Mara and
  plain-text clipboard). Waiting for approval (`planning.plan_needs_approval`).
- 2026-11-28: done.
  - Deviation: the selection stays in `canvas.ts`, because it can't be separated from its
    gestures and element map; the clipboard is in `clipboard.ts`. Copying runs from the
    keydown with `execCommand("copy")`, since WebKit may not fire `copy` without a text
    selection.
  - Real WebKitGTK (`wk-eval.mjs`, now sending `emulateUserGesture`): Ctrl+C put
    "alpha\n\nbeta" on the system clipboard (`wl-paste`); Ctrl+D, zoom keys and readout,
    and the group box all worked.
  - **User test:** all pastes work (in the same note, and text from another app). The
    user found that clicking a text box enters editing, so Ctrl+C copied highlighted text
    only. Fix: with just the caret in a box, Ctrl+C/Ctrl+D act on the whole box and end
    editing. Ctrl+X is excluded, so a whole box is never cut by surprise. UI test added.
  - Bug found by the tests: `elBox` crashed when the strokes observer ran before
    `render()` removed an item deleted in the same transaction. Fixed.
