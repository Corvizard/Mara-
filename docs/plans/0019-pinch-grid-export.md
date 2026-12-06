# Plan: Pinch to resize, grid snapping, export as PNG / Markdown

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-12-06

## Goal

User request (2026-12-06):
1. Pinch to resize text and images.
2. Toggleable grid snapping when transforming objects.
3. Export a note as PNG or Markdown; in Markdown, items are ordered top to bottom, then
   left to right.

All three are local features: they go in the shared app (`mara` and `mara-sync`), nothing
in `mara-server`, nothing sync-related (ADR 0007).

## Context and constraints

- Two fingers on an item today **twist** it (gesture `twist`, `app/src/canvas.ts`
  pointerdown "pointers.size === 2"); two fingers on a selected group turn it (`turn`).
  Pinch must not break either.
- Text boxes have a width `w` and a font size `size` (8–200, `textstyle.ts`); height
  follows the text. Images/links/videos have `w` and `h`.
- Every finished action is one undo step (`NoteDoc.endStep()`), one transaction.
- The page (ADR 0012) clamps items: scaled or snapped items must stay on it (`clampEl`).
- Export must render what the user sees: Markdown boxes (live preview), fonts (bundled
  and installed), images from `mara://` blobs, ink (SVG `#ink`), rotation, arcs.
- `tauri-plugin-dialog` is already a dependency (file picking, `files.rs`).
- No new windows where an in-app popover will do (user preference); a save location is
  the exception (a native save dialog is the reasonable way to pick a folder).

## Prior art

KB: no match for canvas export, pinch-scale or Android file saving
(`just kb-search canvas export png`, `pinch zoom font size`, `android save file content uri`).
Related: `browser-canvas-apps.md:11-20` (drag stalls), `tauri-2-apps.md:11-26` (raw IPC on
Android, relevant if PNG bytes go to Rust).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Gestures | `app/src/canvas.ts` "pointers" section (`Gesture`, pointerdown/move, `endGesture`) | pinch-scale, snapping |
| Text size | `app/src/textstyle.ts` (`MIN_SIZE`, `MAX_SIZE`, `setStyle`) | scaling text |
| Ink | `app/src/ink.ts` (`shiftStrokes`, `previewStrokes`) | group scale, export |
| Toolbar | `app/index.html` `#tools`, `#title-bar`; `app/src/main.ts` | grid toggle, export menu |
| Files | `app/src-tauri/src/files.rs` (dialog use), `lib.rs` (commands) | save dialog + write |
| Tests | `app/tests/ui.test.mjs` phone section (CDP multi-touch) | pinch tests |

## Approach

**1. Pinch to resize (one gesture with twist).** Two fingers on an item scale *and* turn
it at once, like photo apps: scale = finger distance / start distance, about the item's
centre. Images/links/videos: `w`, `h` scale together (proportions kept). Text: `w` and
`size` scale together, so line breaks stay the same (size clamped 8–200; width ≥
`MIN_W`). A dead zone (scale within ±5 %) keeps a pure twist from resizing by accident.
Commit as one transaction + `endStep()`; clamp to the page. Group (`turn` with two
fingers): same, scaling positions about the group centre, text sizes, and ink stroke
points and widths. *(Open question 1.)*

**2. Grid snapping.** A per-device toggle (`localStorage`, like recent colours), button
`#` in the toolbar and key `G`. Grid step 20 canvas units; when on, a faint dot grid is
drawn (CSS background on `#world`, so it pans/zooms for free). Snaps: move (item's
`x`,`y`), group move (selection bounds' top-left), resize (right/bottom edge of unrotated
items), arrow keys (next grid line), new text boxes. Not snapped: pinch (stays smooth),
ink while drawing, rotation (already 90° snap), bend.
Holding Alt skips snapping for one drag.

**3. Export.** "Export…" button in the title bar → small popover: *PNG* / *Markdown*.
- *PNG*: the page if the note has one, otherwise the content bounds + 40 margin, at 2×
  (capped at 8192 px a side), on the theme's background. Technique: clone `#world`'s
  items and ink into an SVG `<foreignObject>` with the app stylesheet, fonts and
  `mara://` images inlined as data URLs, draw it to a `<canvas>`, `toBlob("image/png")`.
  Live embeds (YouTube/Vimeo iframes, remote images) can't be rasterised: they export as
  their URL card. Videos export as their still.
- *Markdown*: one `.md` file. Items sorted into **rows**: by top edge, where an item
  joins the current row if its top lies above the bottom of the row's first item
  (vertical overlap); each row left to right. Text boxes → their Markdown as stored;
  links → `[url](url)`; images/video/audio/files → a placeholder line such as
  `[image: photo.png]`; ink is skipped. Items separated by a blank line.
- Saving: Rust command `export_save(name, bytes)` opens the native save dialog
  (desktop) and writes the file. Android: the dialog returns a `content://` URI, which
  needs `tauri-plugin-fs` to write (user approved adding it, 2026-12-06).

## Steps

- [x] 1. **Spike (gate):** PNG via SVG `foreignObject` on the real WebKitGTK webview
  (`just run` + `scripts/dev/wk-eval.mjs`): does `canvas.toBlob` work or is the canvas
  tainted? Fonts and `mara://` images drawn? If tainted: stop and report alternatives.
- [x] 2. Pinch-scale for one item (`canvas.ts` twist → `twist` with scale) + UI test.
- [x] 3. Pinch-scale for groups (`canvas.ts` `turn`, `ink.ts` scale preview/commit) + test.
- [x] 4. Grid snapping (`canvas.ts`, `index.html`, `styles.css`, `main.ts`) + tests.
- [x] 5. Markdown export: ordering + text (`app/src/export.ts`), Rust `export_save`
  (new `app/src-tauri/src/export.rs`) + tests.
- [x] 6. PNG export (`app/src/export.ts`) + UI test (PNG size, non-blank).
- [x] 7. Android: saving through `tauri-plugin-fs`; check on the emulator.
- [x] 8. Docs: ADR for export format/ordering and pinch semantics; `docs/STATUS.md`.

## Verification

- `just check` (Rust + Playwright). New UI tests: pinch scales an image proportionally and
  a text box's size + width (CDP multi-touch, as the twist tests do), one undo step each;
  snapping lands on multiples of 20 and Alt skips it; Markdown order for a two-row,
  two-column layout and for slightly offset tops; PNG dimensions match bounds × 2.
- Real webview (`just run`): PNG export of a note with Markdown, an image, ink, a rotated
  and an arced box; open the file and compare by eye. Android emulator: pinch and export.

## Risks and open questions

- **WebKitGTK may taint a canvas that drew a `foreignObject` SVG** (older WebKit did),
  which would block `toBlob`. Step 1 settles it before any other export work. Fallbacks
  if so: Rust-side rendering (heavy), or a platform webview snapshot (Linux/Windows
  differ, Android none).
- Installed (non-bundled) fonts can't be fetched as files by the page; PNG export may
  need Rust to return the font bytes (`fonts.rs`) or fall back to the bundled font.
- Open questions for the user (asked 2026-12-06): see the chat; answers go in the Log.

## Log

- 2026-12-06: drafted. User answers: pinch scales and turns at once, items and groups;
  Markdown rows by vertical overlap; media as placeholders; add `tauri-plugin-fs` for
  Android saving. Grid defaults (20 units, per device, `G`, Alt skips) taken as proposed.
- 2026-12-06: spike passed on the real WebKitGTK webview (`just run` + wk-eval): an SVG
  `foreignObject` with styled text and a data-URL image draws to a canvas on the first
  pass, and `toDataURL` works (no taint).
- 2026-12-06: pinch done (`canvas.ts` `scaleRange`, `pinchScale`, `scaleItem`; `ink.ts`
  `rotateStrokes(…, k)`). Phone tests: image, text, drawing, dead zone, undo.
- 2026-12-06: grid (`grid.ts`), "⋯" menu (`notemenu.ts`, replaces the Page button),
  export (`export.ts`, `export.rs`; ADR 0021). Real webview: a note with Markdown, a
  rotated serif box, an arced Caveat box, an image and ink exported to PNG in ~200 ms and
  matched the canvas by eye (fonts, rotation, arc, image, ink). UI tests: Markdown order,
  PNG size, grid on/off, snapped move, Alt, arrow step.
- 2026-12-06: bug found by a stress test on WebKitGTK: a freshly added 10 MB picture was
  missing from the PNG (0.06 MB output). WebKit starts decoding pictures inside the SVG
  only at the first draw; waiting, pre-decoding and small draws don't help. Fix:
  `export.ts` `drawSettled` redraws until a small copy stops changing (200 ms); fresh
  pictures then appear every time (+~300 ms). KB `browser-canvas-apps.md` updated.
- 2026-12-06: Android emulator (`duels_alpha`, mara debug x86_64): Export as Markdown and
  as PNG open the system save dialog (Downloads, name suggested), SAVE writes through
  `content://` (`/sdcard/Download/Android test.md`, `.png`, contents checked). Pinch via
  CDP touch on the WebView: width 240 → 480, font 16 → 32 px. Keyboard hints hidden on
  touch screens. `just check` passes. Done.
- 2026-12-06 (after merge): user feedback on the real app: the dots were excessive, and a
  dragged box left trails on WebKitGTK (the dot background: gone once removed, user confirmed). Dots removed; a snapped drag now shows guide
  lines at the edge it landed on (`canvas.ts` `guides()`, `#snap-x`/`#snap-y`).
