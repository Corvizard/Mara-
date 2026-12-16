# 0028: Colour, font and size on highlighted words as an HTML span

- Date: 2026-12-15
- Status: accepted
- Decided by: user (colour + font + size, span syntax, whole-run restyling), agent wrote it up
- Affects: `app/src/markdown.ts` (styled words section), `app/src/editor.ts` (`styleWords`),
  `app/src/textbar.ts` (`apply`, `styleHighlighted`); plan 0030

## Context

A box's content is Markdown in a `Y.Text` (ADR 0019). B/I/U on highlighted words became
Markdown markers (`**`, `*`, `<u>`), but font, size and colour stayed whole-box (plan 0018)
because Markdown has no syntax for them. The user wanted all three on highlighted words
(2026-12-15). Anything stored must live in the text itself, so it syncs, merges and undoes
like typing.

## Decision

- Store `<span style="color:#rrggbb;font-family:'Name';font-size:1.5em">words</span>`:
  only these three declarations, on one line. Fonts by name (the bundled labels map to
  Mara's faces; other names are installed fonts). Size in `em`, relative to the box.
- Parse strictly (regex + per-value checks) and build CSS only from checked values; never
  parse the text as HTML. A span that doesn't match keeps its words unstyled.
- A highlight touching styled runs restyles their whole run as one span; spans are never
  nested. The box's own value (Ink, its font, its size) takes that declaration off.
- The tags stay hidden on the caret's line too while words are highlighted (styling them;
  user, 2026-12-15: they are long), and show like other markup when a plain caret is on the
  line. Hiding them always was tried and dropped: on Android, hidden text next to the word
  the keyboard is composing makes a Backspace wipe the whole word (emulator, Gboard).

## Alternatives considered

- A Mara-only marker (`{#e5484d|words}`): shorter, but other Markdown apps would show the
  marker as text. Rejected by the user for the standard span.
- Splitting runs exactly at the highlight: more precise, but many more edge cases.
- Rich-text storage (marks outside the text): a format change for every note; out of scope.

## Consequences

- Notes stay plain Markdown; viewers that allow inline HTML (Obsidian, VS Code) show the
  styles. Markdown export carries the spans as they are.
- Sizes follow the box (resize, pinch). Installed fonts are per device, like whole-box
  `sys:` fonts.
- Ink removes a colour instead of storing the theme colour, so words in a coloured box can't
  be set back to the theme ink individually.
- Text bent on an arc shows plain, as it already does for bold and the rest.
