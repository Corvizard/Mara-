// Text boxes (plan 0018, ADR 0019). Every box shows its Markdown statically (markdown.ts);
// only the box being typed in gets an editor (editor.ts). The editor is a separate chunk:
// it starts loading when the app starts and is ready long before the first click.
import type * as Y from "yjs";
import { renderMarkdown, type WordChange } from "./markdown";

type Editor = typeof import("./editor");
let editor: Editor | null = null;
const loading = import("./editor").then((m) => (editor = m));

/** Show a box that isn't being typed in. */
export const showText = renderMarkdown;

/** The ID of the box being typed in, if any. */
export const editingId = (): string | null => editor?.editingId() ?? null;

/** Start typing in a box (see editor.ts); waits for the editor only if it isn't loaded. */
export function startEditing(
  id: string,
  body: HTMLElement,
  text: Y.Text,
  undo: Y.UndoManager,
  onLeave: (to: Element | null) => void,
  at?: { x: number; y: number },
): void {
  if (editor) return editor.startEditing(id, body, text, undo, onLeave, at);
  void loading.then((m) => m.startEditing(id, body, text, undo, onLeave, at));
}

export const stopEditing = (): void => editor?.stopEditing();
export const focusEditor = (): void => editor?.focusEditor();
export const quietKeyboard = (): void => editor?.quietKeyboard();
export const caretOnly = (): boolean => editor?.caretOnly() ?? false;
export const wrapSelection = (open: string, close = open): boolean => editor?.wrapSelection(open, close) ?? false;
export const styleWords = (change: WordChange): boolean => editor?.styleWords(change) ?? false;
