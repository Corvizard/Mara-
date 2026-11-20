// Binds a <textarea> to a Y.Text. A textarea is the plain, robust choice for v1; rich
// text can come later.
import * as Y from "yjs";

/** Grow the textarea to fit its content (the item's height follows its text). */
export function autosize(ta: HTMLTextAreaElement): void {
  ta.style.height = "auto";
  ta.style.height = `${ta.scrollHeight}px`;
}

/** Keep `ta` and `text` in sync. Returns an unbind function. */
export function bindText(ta: HTMLTextAreaElement, text: Y.Text): () => void {
  ta.value = text.toString();

  // Local typing: apply the minimal splice (common prefix and suffix kept), so undo
  // and future merges work per character.
  const onInput = (): void => {
    const old = text.toString();
    const cur = ta.value;
    if (old !== cur) {
      let start = 0;
      while (start < old.length && start < cur.length && old[start] === cur[start]) start++;
      let end = 0;
      while (
        end < old.length - start &&
        end < cur.length - start &&
        old[old.length - 1 - end] === cur[cur.length - 1 - end]
      ) {
        end++;
      }
      text.doc!.transact(() => {
        const removed = old.length - start - end;
        if (removed > 0) text.delete(start, removed);
        const inserted = cur.slice(start, cur.length - end);
        if (inserted) text.insert(start, inserted);
      });
    }
    autosize(ta);
  };

  // Changes from elsewhere (undo/redo, later: sync): update the field, keep the caret.
  const onChange = (): void => {
    const value = text.toString();
    if (ta.value === value) return;
    const { selectionStart: a, selectionEnd: b } = ta;
    ta.value = value;
    ta.setSelectionRange(Math.min(a, value.length), Math.min(b, value.length));
    autosize(ta);
  };

  ta.addEventListener("input", onInput);
  text.observe(onChange);
  return () => {
    ta.removeEventListener("input", onInput);
    text.unobserve(onChange);
  };
}
