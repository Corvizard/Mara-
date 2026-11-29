# Plan: text on a path (bend handle)

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-29

## Goal

Roadmap item 6 (STATUS "Next up", marked a luxury by the user). A text box gets a **bend
handle** that arcs its text, from straight to a full circle, either way (smile or frown).
Drawing a free path for text to follow comes later.

## Context and constraints

- Builds: **mara** and **mara-sync** (shared UI). No core, Rust or sync changes.
- Text boxes are `<textarea>`s (`text.ts`), with whole-box styles (ADR 0015). A textarea
  can't lay text along a curve; SVG `<textPath>` can, and WebKitGTK and Android WebView
  support it.
- New optional item key `bend`: degrees of arc the text spans, −360…360 (negative bends
  the other way); missing or 0 means straight, so old notes are unchanged.
- Undo: one bend drag is one step (`endStep`), like rotate.

## Approach

- **Showing:** a box with `bend ≠ 0` shows an SVG with the text on a circular arc
  (`<path>` + `<textPath>`), using the box's font, size, colour, B/I/U. The
  textarea is hidden. Several lines: each line on its own concentric arc.
- **Editing:** clicking into a bent box shows the textarea straight (as today) while you
  type, and the arc again when you leave it. Editing text along the curve is not planned.
- **Handle:** a third handle at the top middle of a selected text box; drag up/down sets
  the bend; snaps to 0, ±180 and ±360. Shift: 15° steps.
- **Size:** the text's longest line sets the arc's length, so 360° wraps it all the way
  round; the bend sets the radius. The item's box (for selection, page clamping and fit)
  is the arc's bounding box; its stored width `w` applies only straight (while typing).
  A bent box has no resize handle: font size sizes it. (Changed after the first
  real-webview look, see Log; ADR 0017.)
- **Copies** carry `bend` (it's one more style-like key).

## Steps

- [x] 1. `bend` key; SVG rendering of a bent box; bounds for selection/fit/clamp.
- [x] 2. Bend handle and gesture (snap, one undo step); straight while editing.
- [x] 3. UI tests (render, handle, undo, copy, old notes unchanged); real-webview and
      Android check of `<textPath>` with bundled and installed fonts; docs.

## Verification

`just check` with new UI tests; screenshots of bends at 90°, 180°, 360° and −180° in the
real webview (`wk-eval.mjs`) and on the Android emulator.

## Risks and open questions

1. **Editing:** straight while typing, curved otherwise (recommended), or no editing of a
   bent box until you straighten it?
2. **Alignment** on an arc: center the text on the arc's top (recommended), or follow the
   box's left/center/right alignment?
3. Long text past 360° overlaps itself. Shrink-to-fit, or let it overlap (recommended:
   overlap; the user controls size)?

## Log

- 2026-11-29: drafted unattended toward version 1.0; waiting for the user's answers and
  approval.
- 2026-11-29 (after a power cut; the user said "continue unattended"): taken as approval
  with the recommended answers (straight while typing; centred on the arc; long text may
  overlap). Steps 1–2 done: `app/src/arc.ts` (geometry + SVG), `canvas.ts` (`drawBend`,
  bend gesture), `bend` is a style key (`textstyle.ts`), CSS. First version made the
  box width the arc's width; in the real WebKitGTK app short text then barely curved at
  360°, so the text length now sets the arc. Bowls measured at the baseline crowded the
  letters (they point at the centre); a bowl's radius now adds half the ascent.
  Bend drag is in screen pixels (one on-screen box width ≈ full circle, any zoom).
  Verified: `just check` (11 new UI checks); real WebKitGTK app (`wk-eval.mjs`, isolated
  data): 90°, 180°, 360°, −90°, −180° render with Inter; a click edits straight at width
  `w`, leaving shows the arc. Left: Android check, then done.
- 2026-11-29: step 3 done. Android emulator (`org.mara.sync` debug, raw CDP): 90°, 180°,
  360°, −180° render on the arc with Inter, same sizes as WebKitGTK; test boxes undone
  after. Not checked: drawing along a free path (later, if wanted).
