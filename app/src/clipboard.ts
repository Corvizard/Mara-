// Copy, cut, paste and duplicate of canvas selections (plan 0011).
//
// A copy is kept here in memory (items, image bytes, strokes), and the plain text of its
// text boxes goes to the system clipboard. On paste, a clipboard whose text still equals
// the copy's text pastes the full copy; any other text becomes a new text box. Matching
// on plain text avoids custom clipboard types, which webviews handle unevenly.
import {
  addLink,
  addMedia,
  boundsOf,
  currentNote,
  deleteSelected,
  insertElements,
  selectedForCopy,
  viewCenter,
  type NewItem,
} from "./canvas";
import type { Stroke } from "./doc";
import { isTyping, toast } from "./dom";
import { nativeMedia } from "./nativemedia";

interface Copied {
  /** The note it was copied from (pasting there offsets each copy a little more). */
  from: string;
  text: string;
  /** Image bytes are read at copy time: the source note may be closed when pasting. */
  items: (NewItem & { bytes?: Promise<Uint8Array | null> })[];
  strokes: Stroke[];
  pastes: number;
}

let clip: Copied | null = null;

/** Paste Mara's own last copy (the touch bar's Paste; keyboards use the paste event). */
export function pasteCopy(): void {
  if (clip) void paste(clip);
}

function snapshot(): Copied | null {
  const sel = selectedForCopy();
  if (!sel) return null;
  const n = sel.note;
  const items = sel.items.map((it) =>
    it.blob
      ? {
          ...it,
          bytes: fetch(n.blobUrl(it.blob))
            .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(String(r.status)))))
            .then((b) => new Uint8Array(b))
            .catch(() => null),
        }
      : it,
  );
  const text = sel.items
    .filter((it) => it.kind === "text" && it.text?.trim())
    .map((it) => it.text!)
    .join("\n\n");
  return { from: n.id, text, items, strokes: sel.strokes, pastes: 0 };
}

/** Put `text` on the system clipboard from inside a key handler. execCommand("copy")
 *  fires a copy event we fill in; it works in WebKitGTK and Chromium without a
 *  clipboard permission. */
function writeText(text: string): void {
  const onCopy = (e: ClipboardEvent) => {
    if (text) e.clipboardData?.setData("text/plain", text);
    // Nothing to offer other apps, but the clipboard must still become Mara's: an image
    // left on it from before would otherwise be what Ctrl+V pastes.
    else e.clipboardData?.setData("text/html", "<i>Mara</i>");
    e.preventDefault();
  };
  document.addEventListener("copy", onCopy);
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } finally {
    document.removeEventListener("copy", onCopy);
  }
  if (!ok) void navigator.clipboard?.writeText(text).catch(() => {});
}

/** Ctrl+C on the canvas. Returns false when there is nothing to copy. */
export function copySelection(): boolean {
  const snap = snapshot();
  if (!snap) return false;
  clip = snap;
  writeText(snap.text);
  return true;
}

/** Ctrl+X on the canvas. */
export function cutSelection(): boolean {
  if (!copySelection()) return false;
  deleteSelected();
  return true;
}

/** Ctrl+D: copy the selection in place, slightly offset, without touching the clipboard. */
export function duplicateSelection(): boolean {
  const snap = snapshot();
  if (!snap) return false;
  void paste(snap);
  return true;
}

async function paste(snap: Copied): Promise<void> {
  const n = currentNote();
  if (!n) return;
  const same = snap.from === n.id;
  let dx: number;
  let dy: number;
  if (same) {
    snap.pastes += 1;
    dx = dy = 16 * snap.pastes;
  } else {
    // Into another note: centred in view.
    const b = boundsOf(snap.items, snap.strokes);
    const c = viewCenter();
    dx = b ? c.x - (b.x + b.w / 2) : 0;
    dy = b ? c.y - (b.y + b.h / 2) : 0;
  }
  const items: NewItem[] = [];
  for (const { bytes, ...it } of snap.items) {
    const copy = { ...it, x: it.x + dx, y: it.y + dy };
    if (it.blob && !same) {
      // Images and videos live in their note's file: a copy in another note needs the bytes.
      const data = await bytes;
      if (!data) {
        toast("An image couldn't be copied");
        continue;
      }
      try {
        copy.blob = await n.addBlob(data);
      } catch (e) {
        toast(`An image couldn't be copied: ${e}`);
        continue;
      }
      if (currentNote() !== n) return; // switched notes meanwhile
    }
    items.push(copy);
  }
  const strokes = snap.strokes.map((s) => ({ ...s, points: s.points.map((v, k) => v + (k % 2 ? dy : dx)) }));
  insertElements(items, strokes);
}

/** Plain text from another app becomes a text box in the middle of the view. */
function pasteText(text: string): void {
  const c = viewCenter();
  insertElements([{ kind: "text", x: c.x - 120, y: c.y - 17, w: 240, h: 34, text }], []);
}

export function initClipboard(): void {
  window.addEventListener("paste", (e) => {
    const data = e.clipboardData;
    if (!data || !currentNote()) return;
    if (data.files.length) return; // images.ts
    const text = data.getData("text/plain");
    const typing = isTyping();
    if (!text.trim()) {
      // No text: an image or file the webview may be withholding (Linux), else Mara's own
      // copy of something without text.
      e.preventDefault();
      void nativeMedia("clipboard").then((found) => {
        if (found.length) return addMedia(found);
        if (!typing && clip && text === clip.text) return paste(clip);
      });
      return;
    }
    if (typing) return; // into the text field, as usual
    if (clip && text === clip.text) {
      e.preventDefault();
      void paste(clip);
    } else {
      e.preventDefault();
      if (!addLink(text)) pasteText(text); // a lone URL becomes a link (plan 0016)
    }
  });
}
