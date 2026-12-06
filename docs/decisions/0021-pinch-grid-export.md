# 0021: Pinch to scale, grid snapping, and export as PNG / Markdown

- Date: 2026-12-06
- Status: accepted
- Decided by: user (feature request and answers, 2026-12-06) with Claude Code
- Affects: `app/src/canvas.ts` (`twist`, `turn`, `scaleItem`), `app/src/grid.ts`,
  `app/src/export.ts`, `app/src/notemenu.ts`, `app/src-tauri/src/export.rs`; plan 0019

## Context

The user asked for pinch to resize text and images, toggleable grid snapping, and
export as PNG or Markdown (Markdown ordered top to bottom, then left to right). Two
fingers on an item already turned it; the canvas is HTML (Markdown boxes, arcs in SVG,
ink in SVG), so a picture of it needs a renderer that matches what the webview draws.

## Decision

- **Pinch scales and turns in one gesture**, for one item or a selected group (user).
  Text scales its font size and width together, so its lines break the same; media keep
  their proportions; drawings scale points and line width. A 5 % dead zone keeps a plain
  twist from resizing. One transaction, one undo step.
- **Grid snapping is a per-device setting** (`localStorage`, like recent colours), not
  part of the note: it's how this person works on this device, not content. 20-unit grid,
  not drawn: a drag shows a guide line across the canvas where the item's edge snapped
  (a standing dot grid was tried first; the user found it excessive, and trails appeared
  behind dragged boxes on WebKitGTK from the dot background repainting; gone once
  removed, 2026-12-06); moves, group moves, resizes (unrotated items), arrow keys and new
  text boxes snap; Alt during a drag places freely. Pinch and rotation don't snap to it
  (pinch stays smooth; rotation already snaps to quarter turns).
- **PNG is drawn by the webview itself**: a copy of `#items` and `#ink` inside an SVG
  `foreignObject`, with the app's CSS and bundled fonts inlined and pictures as data
  URLs, drawn on a `<canvas>`. Area: the page, or all content plus 40 units; 2× scale,
  capped at 8192 px a side and 32 MP. Live embeds (YouTube/Vimeo frames, web pictures
  without CORS) are left out; videos export as their still.
- **Markdown reading order: rows by vertical overlap.** Items sorted by top; an item
  joins the current row when it overlaps the row's shared band by at least half the
  smaller height; each row is read left to right (user chose this over strict y-then-x).
  Text exports as written (it is Markdown already, ADR 0019), links as links, media as
  placeholder lines like `[audio: name]` (user), drawings are left out. The title is the
  first heading.
- **Saving goes through Rust** (`export_save`): the system save dialog, then
  `tauri-plugin-fs` writes the file, which also opens Android's `content://` targets. The
  page only suggests a file name. The plugin was already compiled in (a dependency of the
  dialog plugin), so it adds no weight.
- The header's **"⋯" menu** holds Page size, Snap to grid and both exports, replacing the
  Page button, so the header keeps one button for less frequent note actions.

## Alternatives considered

- *Pinch scales only, twist removed*: loses the two-finger turn people already use.
- *Strict top-then-left order*: a box a few units higher on the right jumps ahead of its
  left neighbour, and side-by-side columns interleave unpredictably.
- *Per-note grid setting (in `meta`, synced)*: would change other devices' behaviour and
  add synced state for a working preference.
- *Rendering in Rust, or a platform webview snapshot*: Rust would need its own text and
  Markdown layout; snapshots differ per platform and Android has none. The `foreignObject`
  path was verified on WebKitGTK before building on it (plan 0019 Log); Windows and
  Android use Chromium-based webviews, where it is well supported.
- *Copy media beside the Markdown file*: offered; the user chose placeholders.
- *A JS library (html-to-image)*: same technique, plus a dependency.

## Consequences

- A CSS rule that depends on an ancestor outside `#surface > #world` won't apply in the
  PNG; `export.ts` rebuilds only that chain.
- Installed (non-bundled) fonts render in the PNG only where the webview can reach them
  as system fonts (it can on Linux; untested on Windows/Android).
- Text scaled by pinch is limited to sizes 8–200, which also limits a group's scale.
