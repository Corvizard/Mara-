# 0015: Whole-box text styles; bundled fonts plus installed fonts by name

- Date: 2026-11-29
- Status: accepted
- Decided by: user, with agent (plan 0012)
- Affects: **mara** and **mara-sync** (shared UI and app shell). `app/src/textstyle.ts`,
  `app/src/textbar.ts`, `app/src/canvas.ts`, `app/src/fonts/`, `app/src-tauri/src/fonts.rs`.

## Context

Text boxes had one look: the system UI font at 16 px. Users want font, size, colour,
alignment and bold/italic/underline. A note must look the same on every device, but users
also want the fonts installed on their machine. The webview can't list installed fonts
(the Local Font Access API is Chromium-only, not WebKitGTK).

## Decision

- **A style is a set of optional keys on the text item's Y.Map**: `font`, `size`, `color`,
  `align`, `b`, `i`, `u`. A default value is never stored (`setStyle` deletes the key),
  so notes from before styles are unchanged and stay small. The style applies to the whole
  box; inline rich text is a later plan.
- **Four bundled fonts** (OFL, Latin subsets, variable weight, ~365 KB in total): Inter
  (`sans`, the new default), Literata (`serif`), JetBrains Mono (`mono`), Caveat (`hand`).
  They load only when some text uses them. Licenses ship in `app/public/licenses/`.
- **Installed fonts are stored by family name** as `font: "sys:<name>"`. The list comes
  from Rust (`list_fonts`, crate `fontdb`, approved by the user 2026-11-28). On a device
  without that font the text falls back to Inter; the picker shows the name marked "not on
  this device", and the stored choice is kept.
- The default text font changes from the system UI font to Inter. App chrome keeps the
  system font.

## Consequences

- Existing notes look slightly different (Inter instead of the system font); no data
  changes.
- Notes using installed fonts look right only where that font exists; bundled fonts look
  the same everywhere.
- **No installed fonts on Android** (2026-11-29, emulator): Android WebView renders system
  fonts only under generic names (`cursive`, `serif`...), not by their family names; a
  picked "Dancing Script" showed in the default sans while `document.fonts.check` said
  true. The UI hides "More fonts…" there and treats installed fonts as missing. (`fontdb`
  0.24 also has no Android branch; loading `/system/fonts` found 182 families, unusable.)
- Built without fontdb's `fontconfig` feature: on this machine it found 340 families vs
  fontconfig's 343, without the extra crate.
- Styles sync, encrypted where the target is, like any other item key (ADR 0003).

## Alternatives considered

- Only bundled fonts: same look everywhere, but no user fonts. Rejected by the user.
- Per-platform listing without a crate (`fc-list`, registry, `/system/fonts`): three code
  paths to maintain.
