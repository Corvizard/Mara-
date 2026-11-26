# Plan: Page size (bounded canvas) and fit-to-screen on open

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-26

## Goal

1. A note can have a fixed page size (width × height in canvas units) instead of the
   infinite canvas. The default stays infinite.
2. When a note opens on a phone, the view zooms and pans so all its content fits on the
   screen. Today items placed on the desktop can start off-screen.

## Context and constraints

- Build: **mara** only (UI). The page size is stored in the note's Yjs `meta` map. That
  means mara-sync carries it, encrypted, with no sync or Rust changes.
- 1 canvas unit = 1 CSS px at 100% zoom. A 1920 × 1080 page fills a 1920 × 1080 screen at
  100%. The page's top-left corner is the canvas origin (0, 0).
- Minimal: one setting per note, `meta.page = { w, h }`. If the key is absent, the canvas is
  infinite. Units are px only.
- User decisions (2026-11-26): content outside a smaller page stays put, dimmed, with a
  toast; fit on open on phones only, plus a "Fit" button and `F` key everywhere; presets
  (1920 × 1080, 1080 × 1920, A4 794 × 1123); a page-size change is not undoable.
- Every finished user action ends its own undo step (`endStep()`).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| View | `app/src/canvas.ts` viewport section (`applyView`, `zoomAt`), `attachCanvas` | Clamp panning; fit on open |
| Items | `canvas.ts` `endGesture` (move/resize), `createText`, `addImages` | Keep items inside the page |
| Ink | `app/src/ink.ts` `inkDown`/`inkMove` | Clamp stroke points |
| Model | `app/src/doc.ts` `NoteDoc` | `page` getter/setter |
| UI | `app/index.html` `#tools`, `app/src/styles.css` `#world` | Page button + popover, page rectangle |
| Tests | `app/tests/ui.test.mjs` | Desktop + phone cases |

## Approach

- **Model:** `NoteDoc.page: { w, h } | null`, stored in `meta`.
- **Look:** when the canvas is bounded, a page rectangle (`#page`, in `#world` behind the
  items) gets the note background and a soft shadow. The area outside it is dimmed.
- **Limits:**
  - Moving, resizing, creating and pasting clamp an item so its bounding box stays inside
    the page. For a rotated item, that is the box around it as rotated.
  - Ink points are clamped to the page edge.
  - Panning and zooming are clamped so that part of the page always stays on screen.
- **Setting it:** a "Page" button in the header (next to "Fit") opens a small popover with
  presets. It has width and
  height inputs, Apply, and "Infinite". Shrinking the page never deletes or moves content;
  items outside stay where they are, dimmed, and are clamped the next time they move. A
  toast says how many items are outside.
- **Fit on open:** `fitView()` computes the bounds of all items and strokes, or uses the
  page when one is set. It fits them with a margin, never zooming in past 100%. If the note
  is empty, the view stays as it is today. `attachCanvas` calls `fitView()` on narrow
  screens, the same breakpoint the phone layout uses.

## Steps

- [x] 1. `doc.ts`: `page` getter/setter.
- [x] 2. `canvas.ts`: `contentBounds()` and `fitView()`; call it in `attachCanvas` on phone
      widths. Test it in `ui.test.mjs` (phone: an item at x = 1500 is visible after open).
- [x] 3. `index.html`, `styles.css`, `canvas.ts`: page rectangle and dimming; re-render on
      `meta` change, including changes from sync.
- [x] 4. `canvas.ts`, `ink.ts`: clamp move/resize/create/paste/ink, plus pan/zoom.
- [x] 5. `index.html`, ``page.ts`: Page popover, toast for items left
      outside.
- [x] 6. Tests in `ui.test.mjs`: set the page, drag an item past the edge and see it
      clamped, draw past the edge, see the pan limit, go back to Infinite.
- [x] 7. Real webview (`just run`) and Android emulator check. Docs: ADR 0012 (page size
      lives in the note; existing items are kept outside it rather than moved), STATUS.

## Verification

`just check` and `just test-ui` pass. Manual check on the real webview and the Android
emulator: set 1080 × 1920, drag and draw at the edges, reopen the note, fit on open.

## Risks and open questions

- A text item that grows as you type can extend past the bottom edge. It is not clipped,
  and the next move clamps it.
- Undoing a page-size change: `meta` is not tracked by the UndoManager (it also holds the
  title and `topZ`), so a size change can't be undone. Re-applying the old size is easy.

## Log

- 2026-11-26: drafted; user answered the open questions and approved.
- 2026-11-26: steps 1–6 done (build: mara). Page button + panel in the header, next to Fit.
  Tests: 14 new UI checks, mutation-checked (with clamping and fit-on-open disabled, 6
  fail). `just check` passes. ADR 0012 written. Left: step 7 real-webview and Android
  check (needs the user's OK to run the app).
- 2026-11-26: step 7. Android emulator (release arm64 APK, real touch via adb): fit on open,
  Page panel, A4 preset, item drag and ink stop at the edges, pan limit, page size kept
  after restart. Desktop WebKitGTK: app starts and shows Fit/Page (smoke only; no way to
  drive input there). Plan done.
