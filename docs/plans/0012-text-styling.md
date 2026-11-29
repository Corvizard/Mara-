# Plan: text styling (whole box)

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-28

## Goal

Roadmap item 3 (STATUS "Next up"), with the user's choices of 2026-11-28. A text box gets:

- **Font:** a few bundled fonts, plus any font installed on this device (see question 1).
- **Size:** presets Small / Normal / Large / Title (13 / 16 / 24 / 36), plus a custom
  number (8–200).
- **Color**, using the toolbar's existing swatches.
- **Alignment:** left, center, right.
- **Bold, italic, underline**, also with Ctrl+B / Ctrl+I / Ctrl+U.

The style applies to the **whole box**, and to every selected text box at once. Inline
rich text (formatting single words) is the next plan, not this one.

## Context and constraints

- Builds: **mara** and **mara-sync** (shared UI). Listing installed fonts adds a small
  command to the app shell; nothing changes in `mara-core` or sync.
- Text boxes are `<textarea>`s bound to `Y.Text` (`text.ts`), with the item `Y.Map` holding
  x, y, w, z, r. New optional keys on the item: `font`, `size`, `color`, `align`, `b`, `i`,
  `u`. A missing key means the default, so every existing note looks the same as today.
- The style lives in the note, so it syncs, encrypted, like everything else (ADR 0003).
- Undo: style changes are item-map writes, so the UndoManager already tracks them. One
  change is one step (`endStep`).
- **Controls swap into the bottom bar** (user choice). While text is selected, the ink
  section (swatches and widths) becomes font, size, B/I/U, alignment and the swatches,
  which then color the text. It looks the same on phones.
- The webview can't list installed fonts (the Local Font Access API is Chromium-only, not
  WebKitGTK), so Rust has to provide the list.

## Prior art

- KB: no match (`just kb-search font webview tauri bundle`).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Text | `app/src/text.ts`, `app/src/canvas.ts` (`makeEl`, `position`, selection) | Applying styles |
| Toolbar | `app/src/tools.ts`, `app/index.html` (`#tools`), `app/src/styles.css` | The swap |
| Keys | `app/src/main.ts` (`appShortcut`) | Ctrl+B/I/U |
| Fonts | `app/src/fonts/` (new), `app/src-tauri/src/` (a `list_fonts` command) | Bundled and installed fonts |
| Clipboard | `app/src/clipboard.ts`, `canvas.ts` (`NewItem`, `insertElements`) | Copies keep their style |

## Approach

- **Data:**
  - `font` is a bundled ID (`sans`, `serif`, `mono`, `hand`) or `sys:<family name>`.
  - `size` is a number in canvas units, `color` is `fg` or a hex value, `align` is
    `left`, `center` or `right`.
  - `b`, `i` and `u` are true or absent.
- **Rendering:** `position()` also sets these on the textarea (font-family, size, weight,
  style, decoration, color, text-align, line-height of 1.4 × size) and resizes the box.
- **Fonts:**
  - The default text font becomes the bundled Inter (user choice).
  - Bundled fonts are woff2 files in `app/src/fonts/` with their OFL licenses, loaded
    by `@font-face` only when used.
  - Installed fonts come from a `list_fonts` command and show in a searchable list under
    "More fonts…".
  - A `sys:` font that's missing on this device falls back to the default. The picker then
    shows its name marked "not on this device", so the text still shows and the choice
    survives.
- **Toolbar:** with one or more text boxes selected (alone, without drawings), the ink
  section becomes the text controls. They show the first selected box's style, and a
  change applies to all selected boxes in one transaction.
- **Copies** (paste, duplicate) carry the style keys.

## Steps

- [x] 1. Data and rendering: the style keys, `position()`, autosize, copies keeping their
      style (`NewItem`), and the defaults.
- [x] 2. Toolbar swap: font menu, size presets and custom size, B/I/U, alignment, color;
      apply to the selection; Ctrl+B/I/U.
- [x] 3. Bundled fonts: files, licenses, `@font-face`, measured size. Installed fonts:
      `list_fonts` (per question 2), a searchable picker, the missing-font fallback.
- [x] 4. UI tests (each control, multi-box apply, undo, copy keeps the style, old notes
      unchanged); real-webview check of fonts; docs (ARCHITECTURE, STATUS, licenses).

## Verification

`just check` with the new UI tests. A real-webview check that bundled fonts load from the
app (no network) and that installed fonts list and render. App size measured before and
after.

## Risks and open questions

1. **Fonts:** bundled fonts **plus** a picker of installed fonts. *Confirmed by the user
   2026-11-28.*
2. **Listing installed fonts needs Rust code:**
   - **(a)** The `fontdb` crate (pure Rust, MIT/Apache-2.0, maintained with resvg). It's a
     new dependency, so it needs your OK, and it covers Linux, Windows and Android.
   - **(b)** No crate: `fc-list` on Linux, the registry on Windows, `/system/fonts` file
     names on Android. That's three code paths to maintain.

   *Decided: (a), the user approved adding `fontdb` on 2026-11-28.*
3. **Bundled fonts (user, 2026-11-28): four, so every note looks the same on every
   device.** All OFL:
   - **Inter** as the new default sans,
   - Literata (serif),
   - JetBrains Mono (mono),
   - Caveat (handwriting).

   Subset to Latin, with regular, bold and italic where the font has them. *Estimate*:
   400–750 KB in total, measured in step 3 before anything is kept. The files are
   committed with their licenses.
   - Consequence: text in existing notes switches from the system UI font to Inter. The
     look changes slightly; no data changes. App chrome (sidebar, toolbar) keeps the
     system font.
4. Ctrl+B/I/U style the whole box, even while you're typing in it with a word highlighted,
   until inline rich text comes.
5. Notes that use a bundled font look the same everywhere. Notes that use an installed
   font only look right on devices that have it.

## Log

- 2026-11-28: drafted with the user's choices (controls in the bottom bar; presets plus
  custom sizes; bundled plus installed fonts).
- 2026-11-28: questions settled: bundled plus installed confirmed, `fontdb` approved, and
  four bundled fonts with Inter as the default. **Waiting for the user's review of this
  plan** before any code.
- 2026-11-29: the user said "continue unattended" (goal: version 1.0); taken as approval.
  Steps 1–2 done: `app/src/textstyle.ts` (keys, defaults, `setStyle` drops default
  values), `app/src/textbar.ts` (controls), `canvas.ts` "text styling" section. Toolbar
  buttons don't take focus, and a blur into the text controls doesn't drop an empty new
  box, so you can pick a size first and then type.
- 2026-11-29: steps 3–4 done (ADR 0015). Fonts from Fontsource (Latin, variable weight):
  365 KB in total; licenses moved to `app/public/licenses/` so they ship with the app.
  [Later 2026-11-29: the Android path was removed; see the last Log entry.]
  `fontdb` adds 74 KB to the release binary (plain `cargo build --release`, before vs
  after). `fontdb` has **no Android branch**, so `fonts.rs` loads `/system/fonts` itself
  (not yet run on a phone). Real WebKitGTK (`wk-eval.mjs`): all four bundled fonts load,
  `list_fonts` returns 340 families in 183 ms, an installed font renders, focus stays in
  the box. Text mode hides Image and the zoom readout so the bar fits (895 px).
- 2026-11-29 (emulator check, `org.mara.sync` debug): bundled fonts render. `list_fonts`
  with `/system/fonts` found 182 families in 286 ms, but a picked installed font
  ("Dancing Script") rendered in the default sans: Android WebView doesn't expose system
  fonts by family name. Installed fonts are now off on Android (UI hides "More fonts…";
  Rust Android branch removed); ADR 0015 updated.
