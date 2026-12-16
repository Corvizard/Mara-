# Plan: colour, font and size for highlighted words

- status: done
- owner: claude-opus-5-5 · created: 2026-12-15

## Goal

Highlight words in a text box, then pick a colour (swatch or custom), a font or a size: only
those words change. Without a highlight, the whole box changes, as it does today.
User request 2026-12-15 (seen on Android; desktop behaves the same). Both builds.

## Context and constraints

- Colour is whole-box today by design: plan 0018 kept font, size and colour whole-box, and
  only B/I/U act on highlighted words, since Markdown has markers for those (`**`, `*`, `<u>`).
- A box's content is its Markdown text (`Y.Text`, ADR 0019). Inline colour must live in
  that text, so it syncs and undoes like any typing, and shows in Markdown export.
- Markdown has no colour syntax. The `<u>…</u>` underline (user, 2026-11-29) set the
  precedent: a small, fixed HTML subset, recognised by pattern, never injected as HTML.
- Swatch colours are hex values (`#e5484d` …) plus `fg` (the theme's ink, i.e. "no colour").

## Prior art

KB: no match (inline colour in Markdown). The `<u>` handling in `app/src/markdown.ts`
(`styleMarkdown`, the `<u>` loop) is the pattern to copy.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Marker parsing + static view | `app/src/markdown.ts` (`styleMarkdown`, `renderMarkdown`) | add the colour span, like `<u>` |
| Editor live preview | `app/src/editor.ts` (`styling`, `wrapSelection`) | colour while typing; wrap the highlight |
| Swatch → action | `app/src/textbar.ts` (`initTextBar` click, `apply`) | highlight → inline, else whole box |
| Custom colour popover | `app/src/textbar.ts` / colour panel code | same rule for the colour wheel |
| Exports | Markdown export keeps the text as is; PNG export draws the static view | check both |

## Approach

Decided with the user 2026-12-15: colour, font and size; a standard HTML span; restyle the
whole run a highlight touches.

1. **Syntax:** `<span style="color:#e5484d;font-family:'Caveat';font-size:1.5em">words</span>`,
   any of the three declarations, nothing else, on one line. Plain HTML, so Markdown viewers
   that allow inline HTML (Obsidian, VS Code) show it too. A span that doesn't match exactly
   keeps its words unstyled (its tags are hidden like any HTML tag).
2. **Values:** colour `#rrggbb`. Font by its name: the four bundled labels (Inter, Literata,
   JetBrains Mono, Caveat) map to Mara's own faces; any other name is an installed font
   (falls back like a whole-box `sys:` font). Size relative to the box (`em`), so changing the
   box's size or pinching it keeps the proportions.
3. **Safety:** parsed by a strict pattern; CSS is built only from validated values; the
   text is never parsed as HTML.
4. **Applying** (`textbar.ts` `apply`, the one path for swatches, custom colour, font menu,
   font picker, size preset and size field): with words highlighted while typing, the change
   goes on a span; otherwise the whole box. A highlight touching existing spans restyles
   their whole run as one span (no nesting). Choosing the box's own value (Ink, the box font,
   the box size) removes that declaration; an empty span is removed. Per line: a highlight
   over several lines gets one span per line.
5. **Display:** markup hidden off the caret line (already true for HTML tags); the
   static view and the editor both style from `styleMarkdown`'s marks. Text bent on an arc
   shows plain, as it already does for bold and the rest.

## Steps

- [x] 1. `markdown.ts`: parse runs, `Mark.style`, CSS for it in `renderMarkdown`; pure
      `restyleWords(text, from, to, change)` returning the edits and the new highlight.
- [x] 2. `editor.ts`: `styleWords(change)` dispatching those edits as one undo step;
      decorations carry the style.
- [x] 3. `textbar.ts` `apply`: highlighted words → `styleWords`, else whole box.
- [x] 4. UI tests (`app/tests/ui.test.mjs`, after the inline B/I/U block).
- [x] 5. Verify on desktop (real webview) and the Android emulator; PNG and Markdown export.
- [x] 6. Docs: ADR 0028 (inline styles syntax), plan 0018 note, STATUS.

## Verification

UI tests: highlight + swatch makes one coloured span; second colour replaces it; Ink removes
it; undo restores; static view and editor show the colour; a hand-typed bad span stays text.
Real app: desktop and Android emulator, then the user's phone.

## Risks and open questions

- Installed fonts are per device: a span naming one shows in the default font elsewhere
  (same as whole-box `sys:` fonts).
- The text controls show the box's style, not the highlighted words' style.

## Log

- 2026-12-15: drafted after the user's report. Same day the user chose colour + font + size, the HTML span and whole-run restyling; keyboard fix `4c844ea` waits to ship with this in v0.3.13.
- 2026-12-15: built. `just check` passes, including 7 new UI checks (span per highlight, size relative to the box, font, static view, removal by the box's own values, undo, whole box without a highlight). Android emulator (Mara Sync debug): long press selects a word; swatch, size menu (Large) and font menu (Caveat) go on that word only, keyboard stays down; finished box shows red 24px Caveat. Desktop WebKitGTK: a span renders (colour, 2em, JetBrains Mono) with markup hidden; selecting words by hand there is untested (the inspector can't select inside the editor). PNG export clones the box DOM, so the span's style goes along (not pixel-checked).
- 2026-12-15: user asked to hide the span markup on the caret's line. Always hiding broke Android typing in the styled word (Backspace wiped the word; plain words fine), and Backspace/Delete handling around hidden tags didn't help, so it was removed. Now hidden while words are highlighted, shown with a plain caret; Android: style a word with no markup visible, then Backspace + a letter inside it edits correctly ("gseen").
