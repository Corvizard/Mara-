# Plan: text on a path (bend handle)

- status: draft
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
- **Size:** the arc's radius follows from the box width and the bend; the item's box (for
  selection, page clamping and fit) is the arc's bounding box.
- **Copies** carry `bend` (it's one more style-like key).

## Steps

- [ ] 1. `bend` key; SVG rendering of a bent box; bounds for selection/fit/clamp.
- [ ] 2. Bend handle and gesture (snap, one undo step); straight while editing.
- [ ] 3. UI tests (render, handle, undo, copy, old notes unchanged); real-webview and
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
