# Plan: Text tool, tool hotkeys, steady toolbar, GIFs, drag trails

- status: in-progress
- owner: claude-opus-5-5 · created: 2026-12-09
- build: `mara` and `mara-sync` (shared UI in `app/src/`); no core or server change

## Goal

The user's desktop notes on v0.3.10 (2026-12-09):

1. Text button makes a box in the middle of the view. Wanted: click places a box where
   clicked; drag draws the box's width, and text wraps inside it.
2. Selecting text hides most of the toolbar (Text, Media, Record, Link, zoom). It should stay.
3. Esc always returns to the Select tool (and clears the selection).
4. Hotkeys: S select, D draw, E erase, T text.
5. GIFs don't animate in notes.
6. Drag trails ("artifacting") still appear near a selected image and ink (WebKitGTK).

## Context and constraints

- Today: tools are `select | draw | erase` (`app/src/tools.ts`); `V/D/E` already switch
  them (`app/src/main.ts:124-129`); Esc leaves editing and clears the selection but keeps
  the tool (`app/src/canvas.ts:1844`). Double-click on empty canvas already makes a text
  box at that spot (`canvas.ts:1755`), but nobody finds it.
- `#tools.text-mode` hides Text/Media/Link/Record/zoom/ink widths (`styles.css:1600-1611`)
  so the text controls fit (`17dae5e`, toolbar width fix).
- Images are stored byte-for-byte and served with their real type (`src-tauri/src/notes.rs`
  `serve_blob`), so a real `.gif` should animate. Most likely cause: the GIF came in through
  copy/paste from a browser or Discord, which put a single-frame PNG on the clipboard
  (hypothesis; ask the user how it was added).
- Trails: an earlier trail came from the grid dot background (plan 0019 Log); this one is
  near the selection outline/handles (the user's screenshot 2026-12-09).
- Every finished action ends its undo step (`NoteDoc.endStep()`).

## Prior art

KB: no match for WebKitGTK repaint trails; plan 0019 Log (dot background trail).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Tools | `app/src/tools.ts`, `app/index.html:39-41` | add `text` tool, button titles |
| Keys | `app/src/main.ts:105-131`, `app/src/canvas.ts` `canvasKey` | hotkeys, Esc |
| Text creation | `app/src/canvas.ts` `addTextBox`, `createText`, pointer down/up | click/drag to place |
| Toolbar | `app/src/styles.css:1600-1615`, `app/src/textbar.ts` `refresh` | keep tools visible |
| Images | `app/src/images.ts` paste handler, `app/src/canvas.ts:365-372` | GIF |

## Approach

- **Text is a tool, not a one-shot button.** Text button or `T` selects it (cursor: text).
  Click on empty canvas → a box (default width 240) whose top-left is the click, ready to
  type. Drag → a box as wide as the drag (min 40), dashed preview while dragging; height
  ignored, because boxes grow with their text (stated in the button tip). A click on an
  existing text box edits it. After placing one box the tool returns to Select, so the next
  click selects instead of stacking empty boxes (Excalidraw/Miro behave this way). Empty
  boxes left behind are already removed when editing ends (to confirm in step 1).
- **Hotkeys:** S/V select (keep V: it's the common one and already documented), D draw,
  E erase, T text. **Esc**: stop typing, clear selection, Select tool, in one press.
- **Toolbar:** in text mode hide only the ink widths. If the bar no longer fits the window,
  the text controls move to a second row above the tools, instead of hiding tools.
- **GIF:** depends on the user's answer. If pasted: a pasted image that arrived as PNG is
  what the clipboard holds; Mara can't recover the animation from it. What it can do:
  prefer a GIF/file entry when the clipboard carries one, and say in the tip "drag the GIF
  file in, or use Media". If added as a file and still frozen: find why WebKitGTK stops it.
- **Trails:** reproduce with a selected image + rotate handle while dragging; try giving
  the selection outline and handles their own layer (`will-change: transform`) or drawing
  the outline inside the item box; measure before/after with the same drag. Only ship a
  change that removes the trail in the real webview.

## Steps

- [x] 1. Text tool: `tools.ts` (type + setTool), `index.html` (Text button `data-tool`),
      `canvas.ts` (pointer down/move/up for text, preview, back to select), `styles.css`
      (cursor, preview). Playwright test: click places at point; drag sets width.
- [x] 2. Hotkeys and Esc: `main.ts`, `canvas.ts` `canvasKey`; button titles in
      `index.html`. Playwright test: S/D/E/T switch tools; Esc returns to Select.
- [x] 3. Toolbar in text mode: `styles.css`, `textbar.ts` if the second row needs a class.
      Check widths at 800 px and full screen.
- [x] 4. ~~GIF~~ dropped: the user had added the wrong file (2026-12-09). (after the user's answer): `images.ts` paste handler, or a WebKit fix.
- [ ] 5. Trails: reproduce in `just run`, then fix or record what was tried.
- [x] 6. Docs: README tour + tool keys, STATUS.

## Verification

- `just check` (Rust tests, lint, boundary, Playwright).
- Real webview (`just run`): place by click and by drag, typing wraps at the drawn width,
  hotkeys, Esc, toolbar at a narrow and a wide window; a GIF file added via Media animates.

## Risks and open questions

- Q1. How was the GIF added: paste, drag from a browser, or the Media button with a `.gif`?
- Q2. Return to Select after placing one text box (recommended), or keep the Text tool
  until Esc?
- Q3. Keep V as a second key for Select alongside S? (Recommended yes.)
- Trails may be a WebKitGTK/driver bug Mara can only work around; step 5 may end in "can't
  fix here" with the evidence.

## Log

- 2026-12-09: drafted from the user's v0.3.10 notes. Approved; answers: Q1 wrong file (no
  GIF bug), Q2 back to Select after one box, Q3 keep V.
- 2026-12-09: steps 1-3 built. Text tool = gesture `place` in `canvas.ts` (reuses
  `#marquee` with class `place` as the preview); the Text button is `data-tool="text"`;
  `addTextBox` removed. Text mode wraps `#tools` into two rows (`#text-tools` `order: -1`)
  instead of hiding tools. 6 new Playwright checks; `just check` green. Not run in the real
  webview: pure DOM, no IPC. Step 5 (trails) waits for the user: when it appears and whether
  `WEBKIT_DISABLE_DMABUF_RENDERER=1` makes it go away (KB: no match).
