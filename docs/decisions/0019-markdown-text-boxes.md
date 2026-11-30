# 0019: Text boxes hold Markdown, shown as a live preview

- Date: 2026-11-29
- Status: accepted
- Decided by: user, with agent (plan 0018)
- Affects: **mara** and **mara-sync** (shared UI). `app/src/markdown.ts`, `app/src/textbox.ts`,
  `app/src/editor.ts`, `app/src/canvas.ts` (text items), `app/src/textbar.ts`,
  `app/src-tauri/tauri.conf.json` (CSP). Replaces the `<textarea>` (`text.ts`, removed).

## Context

The user wants one text box to work like a document (headings, lists, indentation,
checklists, code, tables, inline styles) without imposing that on the whole note: each box
is its own document. A `<textarea>` can't style parts of its text.

## Decision

- **A box's `Y.Text` holds Markdown** (CommonMark + GitHub tables, strikethrough, task
  lists, autolinks). No migration: old boxes are already valid Markdown. Underline, which
  Markdown lacks, is `<u>…</u>`.
- **Live preview** (like Obsidian's): markup that only marks formatting (`**`, `*`, `~~`,
  backticks, `#`, `>`, `<u>`, a link's `(url)`, code fences) is hidden except on the line
  the caret or a selection is on, where it shows dimmed; outside the editor it is all
  hidden. List bullets, checkboxes and table pipes stay visible. Changed 2026-11-30 from
  "markers kept" after the user tried it on Windows (they wanted the symbols out of the
  way); the stored text is unchanged. Enter is a newline and continues or ends a list; Tab/Shift+Tab
  nest list items (4 spaces).
- **One editor at a time.** Boxes not being typed in are rendered statically
  (`markdown.ts`: Lezer parse → line classes + marked ranges, built with `textContent`,
  never HTML). The box being typed in gets a CodeMirror 6 view bound to its `Y.Text`
  (`y-codemirror.next`'s sync only), styled from the same function and parser, so nothing
  moves when typing starts. Its transaction origin is added to the note's undo manager
  while it is mounted (one undo history; B/I/U wrapping is its own step).
- **The editor is a separate chunk** loaded right after startup (`textbox.ts` facade):
  startup bundle 229 kB (was 153 kB); editor chunk 410 kB.
- **Toolbar:** B/I/U on highlighted words wrap them in Markdown; otherwise they style the
  whole box. Font, size, colour, alignment stay whole-box (the base look).
- **CSP:** `style-src` gains `'unsafe-inline'`: CodeMirror injects its base styles as
  `<style>` elements, which a release build blocked (dev builds don't enforce the CSP).
  Notes never render HTML, so this doesn't open an injection path for note content.

## Alternatives considered

- WYSIWYG (ProseMirror/TipTap; markers vanish): the user chose markers kept; also stores a
  tree, not text.
- Raw text while typing, formatted after: no dependency, but the switch jars in long notes.
- An editor in every box: simple, but heavy for notes with many boxes.
- `@codemirror/lang-markdown` for the static view: pulls HTML/CSS/JS parsers and
  autocomplete into the startup bundle (636 kB); `@lezer/markdown` alone is enough there.

## Consequences

- Text that looked plain before may now show styling (a line starting with `# `, `- `,
  four spaces) — that is standard Markdown.
- Copying a box to other apps gives its Markdown.
- Bent boxes (ADR 0017) draw the text without markers.
