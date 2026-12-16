# Plan: colour for highlighted words

- status: draft
- owner: claude-opus-5-5 · created: 2026-12-15

## Goal

Highlight words in a text box, tap a colour swatch (or pick a custom colour): only those
words change colour. Without a highlight, a swatch colours the whole box, as it does today.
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

1. **Syntax:** `<span style="color:#rrggbb">words</span>`, exactly that form (lower-case
   6-digit hex). It is plain HTML, so other Markdown viewers that allow inline HTML
   (Obsidian, VS Code preview) show the colour too. Anything else stays visible text.
   (Alternative: a shorter private marker like `{#e5484d|words}`: tidier text, but only Mara
   understands it. See question 1.)
2. **Safety:** recognised by a regex, and the colour is set through `element.style.color` from the
   validated hex; the text is never parsed as HTML.
3. **Applying:** with words highlighted while typing, a swatch wraps them. If the words already
   carry a colour span, its colour is replaced, not nested. Picking **Ink** (`fg`) removes the
   span. Without a highlight, the whole-box colour, as now.
4. **Display:** markers hidden off the caret line, like `**` and `<u>` (live preview).

## Steps

- [ ] 1. `markdown.ts`: recognise the colour span (not inside code), give `Mark` an optional
      colour, render it; unit tests in the UI suite.
- [ ] 2. `editor.ts`: a `colorSelection(hex | null)` next to `wrapSelection` (replace / remove an
      existing span); live-preview decoration with the colour.
- [ ] 3. `textbar.ts`: swatch and custom colour use it when words are highlighted.
- [ ] 4. Verify on desktop (WebKitGTK) and the Android emulator; PNG and Markdown export.
- [ ] 5. Docs: plan 0018's whole-box note, ADR (inline colour syntax), STATUS.

## Verification

UI tests: highlight + swatch makes one coloured span; second colour replaces it; Ink removes
it; undo restores; static view and editor show the colour; a hand-typed bad span stays text.
Real app: desktop and Android emulator, then the user's phone.

## Risks and open questions

1. Syntax: standard HTML span (recommended; readable in other apps) or a shorter Mara-only
   marker?
2. Should font and size on highlighted words come too, or colour only for now?
   (Recommend colour only: size changes line height and arcs on bent text.)
3. Overlapping spans (colour part of an already coloured run): split cleanly, or simply
   recolour the whole run the highlight touches? (Recommend the latter: simpler.)

## Log

- 2026-12-15: drafted after the user's report; waiting for approval and answers.
