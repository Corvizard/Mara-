# 0017: Text on an arc: a `bend` key; the text's length sets the arc

- Date: 2026-11-29
- Status: proposed (plan 0014's recommended answers, adopted while the user asked for
  unattended work; the user confirms or overrides)
- Decided by: agent, pending user approval
- Affects: **mara** and **mara-sync** (shared UI). `app/src/arc.ts`, `app/src/canvas.ts`
  (`drawBend`, bend gesture), `app/src/textstyle.ts`.

## Context

Roadmap item 6: bend a text box along an arc, up to a full circle, either way. A
`<textarea>` can't lay text on a curve; SVG `<textPath>` can (WebKitGTK and Android
WebView support it).

## Decision

- **`bend`**: an optional item key, degrees of arc, −360…360 (positive: an arch, centre
  below; negative: a bowl). Missing or 0 is straight; it is one of the style keys
  (ADR 0015), so defaults aren't stored and copies carry it.
- **The text's longest line sets the arc's length**, so 360° always closes the circle
  whatever the text; the radius follows. Each line gets its own concentric arc, centred.
  Text that doesn't fit overlaps itself (no shrink-to-fit).
- **The bent box is sized by its arc** (selection, page clamp, fit). The stored width
  `w` is the straight box's width: a bent box is shown straight at `w` while it is typed
  in. It has no resize handle; font size sizes it.
- Bowl letters point at the centre, so a bowl's radius is measured at the letters' middle
  height, or their tops crowd together.

## Alternatives considered

- Arc spanning the box width (`w`): tried first; in the real app short text barely
  curved even at 360°, and the box was mostly empty.
- Editing text on the curve: needs custom caret and selection handling; out of scope.

## Consequences

- Old notes are unchanged (no `bend` key). Older app versions show a bent box straight.
- Arc sizes use canvas text metrics; when a font finishes loading, bent boxes redraw.
