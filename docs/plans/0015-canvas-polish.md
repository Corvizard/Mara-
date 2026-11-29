# Plan: canvas polish for 1.0 (colour picker, rotate drawings, resize hint, layering test)

- status: approved
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-29

## Goal

The user's requests of 2026-11-29, for 1.0: more colours (a picker), rotating selected
drawings, a visible hint for Shift-resize on images (behaviour unchanged: proportional by
default, Shift stretches; user's choice), and images always below drawings, kept true by
a test.

## Context and constraints

- Builds: **mara** and **mara-sync** (shared UI). No Rust, core or sync changes.
- Images below drawings already holds: `#items` (z-index 0, its own stacking context)
  comes before `#ink` in `#world` (`app/index.html`), so no item can rise above a stroke.
- Strokes are point arrays (`ink.ts`); selection and group moves are plan 0011
  (`canvas.ts` "selection", gesture `group`).
- Every finished action ends its own undo step (`NoteDoc.endStep()`).

## Prior art

KB: no match (colour picker, rotate group).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Swatches | `app/index.html` `#tools`, `app/src/tools.ts`, `app/src/textbar.ts` (text-mode swatches) | colour picker |
| Group selection | `app/src/canvas.ts` `drawSelBox`, `selectionBounds`, gesture `group`, `shiftStrokes` | rotate handle on the selection box |
| Strokes | `app/src/ink.ts` | rotate stroke points |
| Tests | `app/tests/ui.test.mjs` canvas-editing block | new checks |

## Approach

- **Colour picker:** a "+" swatch after the four fixed ones opens the native colour input
  (`<input type="color">`: GTK chooser on Linux, system picker on Windows/Android). The
  picked colour becomes the current ink or text colour, like a swatch. The last 4 custom
  colours appear as swatches (per device, `localStorage`, convenience only).
- **Rotate a selection:** the dashed selection box (shown when drawings or several items are
  selected) gets a rotate handle like a single item's. Dragging turns everything selected
  around the box centre: stroke points are rotated, each item's centre moves around the
  pivot and its `r` adds the angle. Snaps to 90° (Shift: 15° steps), one transaction and
  one undo step. Two-finger twist on a touch selection does the same.
- **Resize hint:** the image resize handle's tooltip says "Resize (Shift: stretch)".
- **Layering:** a UI test checks an image under a stroke: the stroke is hit-tested on top
  (`elementFromPoint`).

## Steps

- [ ] 1. Colour picker (`index.html`, `tools.ts`, `textbar.ts`, CSS) + tests.
- [ ] 2. Rotate a selection (`canvas.ts`, `ink.ts`) + tests (strokes, mixed, undo, snap).
- [ ] 3. Resize hint; layering test; docs (ARCHITECTURE invariant: items below ink).

## Verification

`just check` with new UI tests; real WebKitGTK check of the colour picker (`wk-eval.mjs`)
and a rotated selection; Android emulator: picker opens, twist rotates a selection.

## Risks and open questions

- None blocking. Rotating strokes changes their points (no stored stroke rotation), so a
  rotated thin stroke keeps its width; fine for hand drawing.

## Log

- 2026-11-29: drafted from the user's requests; approved by the user the same day.
