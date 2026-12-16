# Plan: Markdown inside a text box (live styling, markers kept)

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-29

## Goal

The user (2026-11-29, for the first beta): a single text box follows standard Markdown (inline styles,
headings, lists with indentation, checklists, quotes, code blocks, rules, tables), so one
box can be a word-processor-like document, while other boxes stay independent. Not
enforced across the note: each box is its own document.

## User decisions (2026-11-29)

- **Live styling, markers kept** (like Obsidian's source mode): `**bold**` shows bold
  with dimmed `**`; nothing jumps while typing.
- **Enter is a newline** (never "submit"); in a list it continues the list, on an empty
  item it ends it. Tab / Shift+Tab indent and outdent list items.
- **Features:** inline (bold, italic, strikethrough, inline code, links), structure
  (headings, bullet/numbered lists, indentation, quotes), checklists (`- [ ]`, click to
  tick), blocks (code blocks, horizontal rules, tables).
- **Stored as Markdown text** in the existing `Y.Text` (no migration; copies out as
  Markdown; merges per character).
- **Toolbar:** with words selected while typing, B/I/U and Ctrl+B/I/U wrap them in
  Markdown (`**`, `*`, and `<u>` for underline, Markdown has none); with the box selected
  (not typing), they style the whole box as today. Font, size, colour stay whole-box. (Since 2026-12-15 they can also go on highlighted words: plan 0030, ADR 0028.)

## Context and constraints

- Builds: **mara** and **mara-sync** (shared UI). No Rust or sync changes.
- Text boxes are `<textarea>`s bound to `Y.Text` (`text.ts`); whole-box styles (ADR 0015),
  arcs (ADR 0017), autosize, focus rules and many UI tests rely on the textarea.
- Undo: Mara has one `Y.UndoManager` per note; typing must stay in it (one step per
  typing burst, `endStep` on leaving the box).

## Approach

- **Editor: CodeMirror 6** (`@codemirror/state`, `view`, `commands`, `language`,
  `lang-markdown` with GFM: tables, strikethrough, task lists) bound to the box's `Y.Text`
  by **`y-codemirror.next`** using the note's own undo manager. All MIT. (Dependencies:
  need the user's OK; size to be measured, expected a few hundred KB unminified.)
- **Only the box being typed in has an editor.** Other boxes render the same Markdown
  statically: the same Lezer parse and the same CSS classes, so a box looks identical
  with and without its editor (markers kept and dimmed in both). One editor at a time
  keeps notes with many boxes fast.
- Checkbox clicks in a static box toggle `[ ]`/`[x]` in the `Y.Text` (one undo step).
- Links: Ctrl/Cmd+click opens them (with the opener plugin, plan 0016); a plain click
  edits.
- Bent boxes (ADR 0017) draw the text without Markdown markers.
- Whole-box styles become the editor's base font, size, colour and alignment.

## Steps

- [x] 1. Dependencies (on approval); a Markdown renderer for static boxes (parser +
      classes) and its CSS; ADR 0019.
- [x] 2. Editor on focus: CodeMirror bound to `Y.Text` and the note's undo; Enter/list
      continuation, Tab indent; autosize; focus and blur rules carried over (empty box
      dropped, `endStep`).
- [x] 3. Toolbar and shortcuts: inline B/I/U on a selection, whole-box otherwise;
      checklists clickable; links; arcs without markers.
- [x] 4. Port the UI tests from `textarea` to the new boxes; new tests per feature;
      real WebKitGTK and Android checks (IME/keyboard on Android, selection handles);
      docs.

## Verification

`just check` (ported + new UI tests); real WebKitGTK: typing, lists, Tab, checklists,
undo; Android emulator: on-screen keyboard typing, Enter, selection; a note with 100
boxes stays responsive (measure open time).

## Risks and open questions

1. **Dependencies:** CodeMirror 6 packages + `y-codemirror.next` (MIT). OK?
2. Android on-screen keyboards with CodeMirror: generally good, but needs the emulator
   check (step 4).
3. Underline isn't Markdown: `<u>…</u>` is the common convention. OK?

## Log

- 2026-11-29: drafted from the user's answers; waiting for approval.
- 2026-11-29: approved by the user with the dependencies (CodeMirror 6, y-codemirror.next); inline underline stored as `<u>…</u>`.
- 2026-11-29: steps 1–3 done; step 4 partly. `markdown.ts` (Lezer + GFM → line classes and
  marks; static render with textContent; plain text for arcs; task toggle), `editor.ts`
  (CodeMirror + y-codemirror.next sync only, note's undo tracks its origin; list Enter,
  Tab; inline wrap with its own undo step), `textbox.ts` (lazy-loading facade),
  `canvas.ts` (one editor at a time; ticking checkboxes when not editing; `leaveFocus`
  ends editing that outlived its focus), `text.ts` removed. Bundle: startup 153 → 229 kB,
  editor chunk 410 kB (first try with lang-markdown in the static path: 636 kB).
  Release build: the CSP blocked CodeMirror's `<style>` elements (dev doesn't enforce);
  `style-src 'unsafe-inline'` added (ADR 0019). Verified: all UI tests pass (ported from
  the textarea) + 14 new Markdown checks; release WebKitGTK: editor mounts with its base
  styles, no CSP violations, typing styles live. Not verified: real Enter keypresses in
  WebKitGTK (synthetic insertParagraph isn't Enter), Android keyboard, 100-box timing.
- 2026-11-29: Android emulator (real key events via `adb input`): Enter did nothing in a
  plain paragraph. `insertNewlineContinueMarkup` does nothing outside lists and quotes (its
  docs say not to bind it alone); Chromium's default Enter covered the gap in the UI
  tests, Android's input path didn't. Enter now falls back to `insertNewlineAndIndent`.
  After the fix on Android: new lines, list continuation, Enter on an empty item ends the
  list, `**bold**` styled with dimmed markers (screenshot checked).
- 2026-11-30: the user tried 0.3.0 on Windows: formatting worked but the symbols stayed
  visible; they chose **live preview** (symbols hidden except on the caret's line).
  `markdown.ts` marks markup `md-hide` (with the space after `#`/`>`; a link's URL but not
  a bare one); the editor replaces those ranges on lines without the caret or a selection
  (re-decorated on selection changes), the static view hides them with CSS. Empty-looking
  lines keep `min-height: 1lh` (`1.4em` made headings 2.9 px taller). Verified: UI tests
  (hidden away from the caret, shown on its line, no jump when leaving); real WebKitGTK:
  typing line shows its markup, after leaving "Heading with bold and under" at heading size.
- 2026-11-30: 100-box timing (real WebKitGTK, dev build): rendering 100 typical boxes
  (heading, inline styles, link, nested list, task, quote, table) statically: 13–17 ms
  parse + render, 16–18 ms layout (3 runs after a warm-up). Plan done.
