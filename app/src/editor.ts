// The text editor (plan 0018, ADR 0019): a CodeMirror view bound to the Y.Text of the one
// box being typed in; its edits go into the note's single undo history. Loaded as its own
// chunk right after startup (textbox.ts), so the app starts without it.
import { deleteMarkupBackward, insertNewlineContinueMarkup, markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { indentLess, indentMore, insertNewlineAndIndent, insertTab } from "@codemirror/commands";
import { indentUnit, syntaxTree } from "@codemirror/language";
import { EditorSelection, EditorState } from "@codemirror/state";
import { Decoration, EditorView, keymap, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { ySync, ySyncFacet, YSyncConfig } from "y-codemirror.next";
import type * as Y from "yjs";
import { parseMarkdown, renderMarkdown, restyleWords, styleMarkdown, toggleTask, wordCss, type WordChange } from "./markdown";

function decorations(view: EditorView): DecorationSet {
  const text = view.state.doc.toString();
  const { lines, marks } = styleMarkdown(text, parseMarkdown(text));
  const ranges = [];
  for (let k = 0; k < lines.length; k++) {
    if (lines[k].length) ranges.push(Decoration.line({ class: lines[k].join(" ") }).range(view.state.doc.line(k + 1).from));
  }
  // Live preview: markup shows (dimmed) only on the lines the caret or a selection is on.
  const doc = view.state.doc;
  const active = new Set<number>();
  for (const r of view.state.selection.ranges) {
    for (let k = doc.lineAt(r.from).number; k <= doc.lineAt(r.to).number; k++) active.add(k);
  }
  // A styled span's long tags stay hidden while words are highlighted (styling them), and
  // show like other markup when a plain caret is on the line: hidden text next to the word
  // being typed breaks Android keyboards' editing of that word (checked on the emulator).
  const highlighting = view.state.selection.ranges.some((r) => !r.empty);
  for (const m of marks) {
    if (m.cls === "md-hide") {
      if (!(m.always && highlighting) && active.has(doc.lineAt(m.from).number)) ranges.push(Decoration.mark({ class: "md-mark" }).range(m.from, m.to));
      else ranges.push(Decoration.replace({}).range(m.from, m.to));
      continue;
    }
    const attributes: Record<string, string> | undefined =
      m.cls === "md-task" ? { "data-pos": String(m.from) } : m.style ? { style: wordCss(m.style) } : undefined;
    ranges.push(Decoration.mark({ class: m.cls, attributes }).range(m.from, m.to));
  }
  return Decoration.set(ranges, true);
}

/** The same classes as a static box, so starting to type changes nothing on screen. */
const styling = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = decorations(view);
    }
    update(u: ViewUpdate): void {
      if (u.docChanged || u.selectionSet || u.focusChanged) this.decorations = decorations(u.view);
    }
  },
  { decorations: (v) => v.decorations },
);

/** Tab indents a list item (4 spaces: a nested item under "- " or "1. "); elsewhere it
 *  inserts a tab. */
function tab(view: EditorView): boolean {
  const pos = view.state.selection.main.head;
  for (let n: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(view.state).resolveInner(pos, -1); n; n = n.parent) {
    if (n.name === "ListItem") return indentMore(view);
  }
  return insertTab(view);
}

interface Session {
  id: string;
  view: EditorView;
  body: HTMLElement;
  text: Y.Text;
  undo: Y.UndoManager;
  config: YSyncConfig;
}

let session: Session | null = null;

/** The ID of the box being typed in, if any. */
export const editingId = (): string | null => session?.id ?? null;

/** Start typing in a box: an editor replaces its static view, with the caret at the
 *  screen point `at` (where it was clicked) or at the end. `onLeave` runs when focus
 *  leaves the editor (with where it went). */
export function startEditing(
  id: string,
  body: HTMLElement,
  text: Y.Text,
  undo: Y.UndoManager,
  onLeave: (to: Element | null) => void,
  at?: { x: number; y: number },
): void {
  if (session?.id === id) {
    session.view.focus();
    return;
  }
  stopEditing();
  const config = new YSyncConfig(text, null);
  // The binding writes with `config` as the transaction origin; undo must track it.
  undo.addTrackedOrigin(config);
  const view = new EditorView({
    state: EditorState.create({
      doc: text.toString(),
      extensions: [
        markdown({ base: markdownLanguage, addKeymap: false }),
        indentUnit.of("    "),
        EditorView.lineWrapping,
        EditorView.contentAttributes.of({ spellcheck: "true", autocapitalize: "sentences" }),
        keymap.of([
          // Enter is always a new line; in a list it continues (or ends) the list. The
          // markup command does nothing outside lists and quotes, so it needs the plain
          // newline after it (Android relies on this binding; Chromium covered the gap).
          { key: "Enter", run: (v) => insertNewlineContinueMarkup(v) || insertNewlineAndIndent(v) },
          { key: "Backspace", run: deleteMarkupBackward },
          { key: "Tab", run: tab },
          { key: "Shift-Tab", run: indentLess },
        ]),
        ySyncFacet.of(config),
        ySync,
        styling,
        EditorView.domEventHandlers({
          mousedown: (e, v) => {
            const box = (e.target as Element).closest<HTMLElement>(".md-task");
            if (!box?.dataset.pos) return false;
            e.preventDefault();
            const pos = Number(box.dataset.pos);
            const doc = v.state.doc.toString();
            const next = toggleTask(doc, pos);
            if (next !== null) v.dispatch({ changes: { from: pos + 1, to: pos + 2, insert: next[pos + 1] } });
            return true;
          },
          // A tap in the box brings the keyboard back after a toolbar tap kept it down.
          pointerdown: (_e, v) => {
            v.contentDOM.removeAttribute("inputmode");
            return false;
          },
          blur: (e, v) => {
            // Leave once the focus has moved, not during the move: removing the editor
            // while Android hands the keyboard to the field that got focus (the title)
            // leaves the keyboard on the removed editor, and typing goes nowhere. Skipped
            // if this editor got focus back or another box started meanwhile.
            const to = e.relatedTarget as Element | null;
            setTimeout(() => {
              if (session?.view === v && !v.hasFocus) onLeave(to);
            });
            return false;
          },
        }),
      ],
    }),
  });
  body.replaceChildren(view.dom);
  session = { id, view, body, text, undo, config };
  const pos = at ? view.posAtCoords(at) : null;
  view.dispatch({ selection: EditorSelection.cursor(pos ?? view.state.doc.length) });
  view.focus();
}

/** Stop typing: the box goes back to its static view. */
export function stopEditing(): void {
  const s = session;
  if (!s) return;
  session = null;
  s.undo.removeTrackedOrigin(s.config);
  s.view.destroy();
  renderMarkdown(s.body, s.text.toString());
}

/** Give the caret back to the box being typed in (after a toolbar control). */
export function focusEditor(): void {
  session?.view.focus();
}

/** Keep the on-screen keyboard down after a toolbar tap (touch): the box stays in typing
 *  mode with its caret and highlight, and the keyboard returns on the next tap in the box. */
export function quietKeyboard(): void {
  session?.view.contentDOM.setAttribute("inputmode", "none");
}

/** Colour, font or size on the highlighted words (plan 0030), as its own undo step; the
 *  words stay highlighted. False when nothing is highlighted. */
export function styleWords(change: WordChange): boolean {
  const view = session?.view;
  if (!session || !view) return false;
  const { from, to } = view.state.selection.main;
  const edit = restyleWords(view.state.doc.toString(), from, to, change);
  if (!edit) return false;
  if (edit.changes.length) {
    session.undo.stopCapturing();
    view.dispatch({ changes: edit.changes, selection: EditorSelection.range(edit.anchor, edit.head) });
    session.undo.stopCapturing();
  }
  view.focus();
  return true;
}

/** True while typing with nothing highlighted (just the caret). */
export function caretOnly(): boolean {
  return !!session && session.view.state.selection.main.empty;
}

/** Wrap the highlighted words in Markdown markers, or unwrap them if already wrapped
 *  (plan 0018: B/I/U on a selection). False when nothing is highlighted. */
export function wrapSelection(open: string, close = open): boolean {
  const view = session?.view;
  if (!session || !view || view.state.selection.main.empty) return false;
  // Its own undo step, apart from the typing around it.
  session.undo.stopCapturing();
  const { from, to } = view.state.selection.main;
  const doc = view.state.doc;
  const inner = doc.sliceString(from, to);
  const before = doc.sliceString(Math.max(0, from - open.length), from);
  const after = doc.sliceString(to, to + close.length);
  if (before === open && after === close) {
    view.dispatch({
      changes: [
        { from: from - open.length, to: from },
        { from: to, to: to + close.length },
      ],
      selection: EditorSelection.range(from - open.length, to - open.length),
    });
  } else if (inner.startsWith(open) && inner.endsWith(close) && inner.length >= open.length + close.length) {
    const plain = inner.slice(open.length, inner.length - close.length);
    view.dispatch({ changes: { from, to, insert: plain }, selection: EditorSelection.range(from, from + plain.length) });
  } else {
    view.dispatch({
      changes: { from, to, insert: open + inner + close },
      selection: EditorSelection.range(from + open.length, to + open.length),
    });
  }
  session.undo.stopCapturing();
  view.focus();
  return true;
}
