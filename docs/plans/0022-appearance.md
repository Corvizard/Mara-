# Plan: Appearance: colour themes and a sidebar emblem

- status: done (user, 2026-12-07: "if cheap and low break risk, implement now")
- owner: claude-opus-5-5 · created: 2026-12-07

## Goal

Users customize how the app looks: a colour theme (presets, or any of its colours changed)
and an optional decorative image ("emblem") in the note list sidebar. Groundwork that later
work (more presets, fonts, syncing the choice) builds on without rewrites.

## Context and constraints

- Both builds (`mara`, `mara-sync`; ADR 0007): plain UI, no Rust, no dependency, no network.
  Weight in the local build: one small module and one popover.
- The UI's colours are already six CSS variables on `:root` (`--bg`, `--fg`, `--muted`,
  `--panel`, `--line`, `--accent`; light and dark sets by `prefers-color-scheme`) in
  `app/src/styles.css`. Status colours (danger red, success green), shadows and the media
  overlay stay fixed.
- Per device, like Snap to grid and recent colours (`localStorage`). Not synced: syncing
  settings is its own question (encrypted settings note?) for later.
- Pickers pop out of Mara's own UI (memory: no new windows): colours use the existing custom
  colour popover (`colorpanel.ts`), opened from a theme swatch; the image uses a file input
  like Media.
- Note content (text, ink colours) is not themed: it belongs to the note.

## Prior art

KB: no match (searched "css theme custom properties webview").

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Colour variables | `app/src/styles.css` `:root` (top) | What a theme sets |
| ⋯ menu | `app/index.html` `#more-panel`, `app/src/notemenu.ts` | Where "Appearance…" goes |
| Colour popover | `app/src/colorpanel.ts` | Reused for theme colours |
| Sidebar | `app/index.html` `#sidebar`, `styles.css` `#sidebar` | Emblem place |
| UI tests | `app/tests/ui.test.mjs` | Stand-in tests |

## Approach

- `app/src/theme.ts`: `Theme = { base: "system" | "light" | "dark", colors: {bg?, fg?, …},
  emblem: string | null }` in `localStorage` (`mara.theme`). `applyTheme()` sets
  `data-theme` on `<html>` (CSS: light/dark sets selectable regardless of the system), then
  each chosen colour as an inline custom property (overriding the base). Applied before the
  first paint (`main.ts` start).
- Presets are data: System, Light, Dark, plus a few named ones (e.g. Sepia, Midnight,
  Forest), each a base and colours. Picking one replaces the colours; editing a colour
  afterwards is "Custom".
- Appearance popover (⋯ → Appearance…): preset buttons; one row per colour (swatch opens
  the colour popover; Reset); emblem: Choose image… / Remove.
- `colorpanel.ts` gains `openColorPanel(anchor, colour, pick)` for any anchor; the toolbar
  swatch keeps its behaviour.
- Emblem: chosen image (raster types only) drawn onto a canvas at most 320 px on the long
  side, stored as a WebP/PNG data URL (tens of KB), shown as an `<img>` at the sidebar's
  bottom (`object-fit: contain`, max height ~160 px, not interactive). Re-encoding drops
  metadata and anything that isn't pixels.

## Steps

- [x] 1. `theme.ts`, `styles.css` (`data-theme` sets, emblem), `index.html` (menu item,
  popover, `<img id="emblem">`), `notemenu.ts`, `main.ts`; `colorpanel.ts` anchor API.
- [x] 2. UI tests: preset applies and persists over reload; a custom colour sets the
  variable; emblem shows, survives reload, Remove clears it; mara bundle stays sync-free.
- [x] 3. Real webview check (`just run`, wk-eval) and docs (ARCHITECTURE, STATUS).

## Verification

`just check` (UI tests above); real WebKitGTK webview: theme switch, colour popover from a
theme swatch, emblem from a file.

## Risks and open questions

- Low-contrast custom colours can make the UI unreadable: Reset per colour and the System
  preset always restore it (the popover itself uses the theme, so keep the reset buttons
  reachable; no contrast checks for now).
- `localStorage` per webview origin: `mara` and `mara-sync` on one PC keep separate themes
  (fine; matches the other per-device settings).

## Log

- 2026-12-07: drafted; user asked for groundwork and to implement now if cheap and low risk.
- 2026-12-07: built (both builds). 14 UI tests (presets, colour via the popover, emblem,
  reload, reset, remove, Escape); real WebKitGTK webview: Midnight applied, emblem stored as
  a 6.6 KB WebP (320 px), the colour popover opens below a theme swatch with the panel kept
  open. Not checked: Android (same webview code; file input as Media). Later ideas: more
  presets, syncing the choice, UI font.
- 2026-12-07: user: more control over the picture, "a backdrop around the app" (e.g. stars
  around the sidebar and toolbar), without clutter. Decided with the user: **one shared
  backdrop** seen through ticked parts (Sidebar, Top bar, Canvas, Toolbar), replacing the
  sidebar emblem (never released); own images only. `app/src/backdrop.ts`: each ticked
  part draws the picture in a `::before` layer shifted by its place in the window (no
  `background-attachment: fixed`: unreliable on Android), so the parts read as one
  picture; Fill/Fit/Tile, opacity, and an Adjust mode (drag, wheel, two-finger pinch)
  over the whole window. Images up to 1920 px (WebP). Appearance panel: Colours and
  Backdrop are collapsed `<details>`; backdrop controls appear only with a picture.
  Checked: 24 appearance UI tests; real WebKitGTK webview (stars continuous across
  sidebar, top bar and toolbar; adjust mode); Android emulator (sidebar + toolbar, real
  pinch via CDP touch tripled the size).
- 2026-12-07: user: keep the shared backdrop but allow other pictures per area ("all areas
  one image, two sharing one, each its own"). Now up to four pictures (thumbnails, "+ Add"),
  each with its own parts, fit, opacity and placement; one picture per part (ticking a part
  moves it). Settings per part element instead of `<html>`; the single-picture form loads
  as picture 1. Checked: UI tests (second picture, part moves, remove frees parts);
  desktop webview (stars on sidebar + toolbar, a gradient on the top bar).
