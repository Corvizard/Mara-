# 0012: Optional page size stored in the note

- Date: 2026-11-26
- Status: accepted
- Decided by: user, with agent (plan 0007)
- Affects: `app/src/doc.ts` (`NoteDoc.page`), `app/src/canvas.ts` (page section), `app/src/page.ts`

## Context

The user wanted a note to be able to have a fixed size, set as a resolution, instead of
only the infinite canvas.

## Decision

- `meta.page = { w, h }` in the note's Yjs doc, in canvas units (1 unit = 1 CSS px at 100%
  zoom), with the top-left corner at (0, 0). If the key is absent, the canvas is infinite
  (the default, and every older note).
- The limit applies to new input only. Moving, resizing, rotating, creating and pasting
  keep an item's rotated bounding box on the page, new ink is clamped to it, and panning
  keeps part of it on screen.
- Making the page smaller never moves or deletes content. Items left outside are dimmed
  and a toast counts them; they move inside the next time they are moved.
- Changing the size is not undoable, because `meta` (title, `topZ`) is not tracked by the
  UndoManager.

## Alternatives considered

- *App-wide setting:* different notes want different paper, and a per-note value syncs
  with the note at no extra cost.
- *Move or clip content when the page shrinks:* that rewrites or hides the user's work
  without asking. Dimming shows the problem without losing anything.
- *Undoable size changes:* adding `meta` to the UndoManager would also undo title edits.

## Consequences

- No Rust or sync change: the size travels inside the doc, so it is encrypted wherever the
  note is.
- A text box that grows while typing can still extend past the bottom edge. Clamping only
  happens on the actions listed above.
