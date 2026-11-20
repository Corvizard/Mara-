// The infinite canvas: pan/zoom, item rendering, select/move/resize, and pointer routing.
// Mechanics adapted from cavnit's controller canvas.
import * as Y from "yjs";
import type { Item, NoteDoc } from "./doc";
import { $, isTyping, uid } from "./dom";
import { attachInk, inkDown, inkMove, inkUp } from "./ink";
import { autosize, bindText } from "./text";
import { tools } from "./tools";

type Point = { x: number; y: number };

const surface = $("surface");
const world = $("world");
const itemsEl = $("items");

const MIN_W = 60;
const view = { x: 40, y: 40, s: 1 };
let note: NoteDoc | null = null;
let selected: string | null = null;
const els = new Map<string, { el: HTMLDivElement; unbind: () => void }>();

/* ------------------------------------------------------------- viewport --- */

function applyView(): void {
  world.style.transform = `translate(${view.x}px, ${view.y}px) scale(${view.s})`;
  surface.style.setProperty("--inv", String(1 / view.s));
}

/** Screen pixels -> canvas coordinates. */
function toCanvas(clientX: number, clientY: number): Point {
  const r = surface.getBoundingClientRect();
  return { x: (clientX - r.left - view.x) / view.s, y: (clientY - r.top - view.y) / view.s };
}

function zoomAt(clientX: number, clientY: number, scale: number): void {
  const p = toCanvas(clientX, clientY);
  const r = surface.getBoundingClientRect();
  view.s = Math.min(8, Math.max(0.1, scale));
  view.x = clientX - r.left - p.x * view.s;
  view.y = clientY - r.top - p.y * view.s;
  applyView();
}

/* ------------------------------------------------------------ rendering --- */

function position(el: HTMLDivElement, m: Item): void {
  el.style.left = `${m.get("x")}px`;
  el.style.top = `${m.get("y")}px`;
  el.style.width = `${m.get("w")}px`;
  if (m.get("kind") === "image") el.style.height = `${m.get("h")}px`;
  el.style.zIndex = String(m.get("z") ?? 0);
  const r = (m.get("r") as number | undefined) ?? 0;
  el.style.transform = r ? `rotate(${r}deg)` : "";
}

const rotationOf = (m: Item | undefined): number => (m?.get("r") as number | undefined) ?? 0;
const deg = (rad: number): number => (rad * 180) / Math.PI;

/** Normalize to [0, 360) and snap to the nearest quarter turn when within 4°. */
function snapAngle(r: number, step = 0): number {
  let a = ((r % 360) + 360) % 360;
  if (step) a = Math.round(a / step) * step;
  for (const k of [0, 90, 180, 270, 360]) if (Math.abs(a - k) < 4) a = k;
  return (Math.round(a * 10) / 10) % 360;
}

function makeEl(id: string, m: Item): { el: HTMLDivElement; unbind: () => void } {
  const el = document.createElement("div");
  el.className = "item";
  el.dataset.id = id;
  const handle = document.createElement("div");
  handle.className = "handle";
  const rotate = document.createElement("div");
  rotate.className = "rotate";
  rotate.title = "Rotate (Shift: 15° steps)";
  if (m.get("kind") === "image") {
    el.classList.add("image");
    const img = document.createElement("img");
    img.draggable = false;
    img.alt = "";
    img.src = note!.blobUrl(m.get("blob") as string);
    el.append(img, handle, rotate);
    return { el, unbind: () => {} };
  }
  const ta = document.createElement("textarea");
  ta.rows = 1;
  ta.spellcheck = true;
  el.append(ta, handle, rotate);
  const unbind = bindText(ta, m.get("text") as Y.Text);
  // Leaving a text box ends its typing step; one left empty is dropped.
  ta.addEventListener("blur", () => {
    if (!note?.items.has(id)) return;
    if (!ta.value.trim()) note.items.delete(id);
    note.endStep();
  });
  return { el, unbind };
}

let dragging: string | null = null;

function render(): void {
  if (!note) return;
  const seen = new Set<string>();
  note.items.forEach((m, id) => {
    seen.add(id);
    let rec = els.get(id);
    const isNew = !rec;
    if (!rec) {
      rec = makeEl(id, m);
      els.set(id, rec);
      itemsEl.append(rec.el);
    }
    if (dragging === id) return;
    const oldWidth = rec.el.style.width;
    position(rec.el, m);
    // Typing resizes its own box (text.ts); here only new or re-widened boxes need it,
    // so a keystroke doesn't force a layout pass for every box on the canvas.
    const ta = rec.el.querySelector("textarea");
    if (ta && (isNew || rec.el.style.width !== oldWidth)) autosize(ta);
  });
  for (const [id, rec] of els) {
    if (seen.has(id)) continue;
    rec.unbind();
    rec.el.remove();
    els.delete(id);
    if (selected === id) select(null); // also disables the delete button
  }
}

function select(id: string | null): void {
  selected = id;
  for (const [itemId, rec] of els) rec.el.classList.toggle("selected", itemId === id);
  $<HTMLButtonElement>("delete-item").disabled = id === null;
}

/** Delete the selected item (Delete key, or the toolbar button on touch screens). */
export function deleteSelected(): void {
  if (!selected || !note) return;
  note.items.delete(selected);
  note.endStep();
  select(null);
}

function textareaOf(id: string): HTMLTextAreaElement | undefined {
  return els.get(id)?.el.querySelector("textarea") ?? undefined;
}

const MAX_IMAGE = 480; // largest side of a newly placed image, in canvas units

/** Place images (from paste, drop or the file picker) at `p`, cascading if several. */
export async function addImages(files: Iterable<File>, at?: Point): Promise<void> {
  if (!note) return;
  const n = note;
  let p = at ?? viewCenter();
  for (const file of files) {
    let blob: string;
    let size: { w: number; h: number };
    try {
      // Read the file exactly once, right away: Android grants only short-lived access
      // to a picked photo, so a second read fails (NotReadableError).
      const bytes = new Uint8Array(await file.arrayBuffer());
      size = await naturalSize(new Blob([bytes], { type: file.type }));
      blob = await n.addBlob(bytes);
    } catch (e) {
      toast(`Couldn't add ${file.name || "image"}: ${e}`);
      continue;
    }
    if (note !== n) return; // switched notes meanwhile
    const scale = Math.min(1, MAX_IMAGE / Math.max(size.w, size.h));
    const w = Math.round(size.w * scale);
    const h = Math.round(size.h * scale);
    const id = uid();
    n.doc.transact(() => {
      const m = new Y.Map<unknown>();
      m.set("kind", "image");
      m.set("blob", blob);
      m.set("x", Math.round(p.x - w / 2));
      m.set("y", Math.round(p.y - h / 2));
      m.set("w", w);
      m.set("h", h);
      m.set("z", n.nextZ());
      n.items.set(id, m);
    });
    n.endStep();
    select(id);
    p = { x: p.x + 24, y: p.y + 24 };
  }
}

/** Pixel size of image bytes (decoded locally; nothing is uploaded anywhere). */
async function naturalSize(data: Blob): Promise<{ w: number; h: number }> {
  const url = URL.createObjectURL(data);
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    return { w: img.naturalWidth || 1, h: img.naturalHeight || 1 };
  } catch {
    throw new Error("not a readable image");
  } finally {
    URL.revokeObjectURL(url);
  }
}

function viewCenter(): Point {
  const r = surface.getBoundingClientRect();
  return toCanvas(r.left + r.width / 2, r.top + r.height / 2);
}

let toastTimer = 0;
export function toast(message: string): void {
  const t = $("toast");
  t.textContent = message;
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => t.classList.remove("show"), 4000);
}

function createText(p: Point): void {
  if (!note) return;
  const n = note;
  const id = uid();
  n.doc.transact(() => {
    const m = new Y.Map<unknown>();
    m.set("kind", "text");
    m.set("x", Math.round(p.x));
    m.set("y", Math.round(p.y - 14));
    m.set("w", 240);
    m.set("z", n.nextZ());
    m.set("text", new Y.Text());
    n.items.set(id, m);
  });
  n.endStep();
  select(id);
  textareaOf(id)?.focus();
}

/** Show a note on the canvas (replacing the previous one). */
export function attachCanvas(n: NoteDoc): void {
  note?.items.unobserveDeep(render);
  for (const rec of els.values()) {
    rec.unbind();
    rec.el.remove();
  }
  els.clear();
  selected = null;
  note = n;
  n.items.observeDeep(render);
  render();
  attachInk(n);
  Object.assign(view, { x: 40, y: 40, s: 1 });
  applyView();
}

/* -------------------------------------------------------------- pointers --- */

type Gesture =
  | { kind: "pan"; sx: number; sy: number; vx: number; vy: number }
  | { kind: "move"; id: string; el: HTMLDivElement; start: Point; ox: number; oy: number; moved: boolean }
  | { kind: "resize"; id: string; el: HTMLDivElement; start: Point; ow: number; oh: number; image: boolean; rad: number }
  | { kind: "ink" }
  | { kind: "pinch"; d0: number; s0: number; anchor: Point }
  /** Rotate handle: angle of the pointer around the item's centre. */
  | { kind: "rotate"; id: string; el: HTMLDivElement; cx: number; cy: number; a0: number; r0: number }
  /** Two fingers that started on an item: the angle between them turns it. */
  | { kind: "twist"; id: string; el: HTMLDivElement; a0: number; r0: number };

const pointers = new Map<number, { x: number; y: number }>();
let gesture: Gesture | null = null;
let spaceHeld = false;

function startPan(e: PointerEvent): void {
  gesture = { kind: "pan", sx: e.clientX, sy: e.clientY, vx: view.x, vy: view.y };
}

function pinchState(): { mid: Point; dist: number; angle: number } {
  const [a, b] = [...pointers.values()];
  return {
    mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
    dist: Math.hypot(a.x - b.x, a.y - b.y) || 1,
    angle: Math.atan2(b.y - a.y, b.x - a.x),
  };
}

function endGesture(cancelled: boolean): void {
  const g = gesture;
  gesture = null;
  dragging = null;
  if (!g || !note) return;
  const n = note;
  if (g.kind === "ink") inkUp(cancelled);
  if (g.kind === "move") {
    const m = n.items.get(g.id);
    if (!m) return;
    if (g.moved && !cancelled) {
      // One transaction per drag: one saved update and one undo step.
      n.doc.transact(() => {
        m.set("x", Math.round(parseFloat(g.el.style.left)));
        m.set("y", Math.round(parseFloat(g.el.style.top)));
        m.set("z", n.nextZ());
      });
      n.endStep();
    } else {
      position(g.el, m);
      if (!g.moved) textareaOf(g.id)?.focus(); // a click (no drag) edits the text
    }
  }
  if (g.kind === "rotate" || g.kind === "twist") {
    const m = n.items.get(g.id);
    const r = parseFloat(g.el.dataset.r ?? "");
    if (m && !cancelled && !Number.isNaN(r) && r !== rotationOf(m)) {
      m.set("r", r);
      n.endStep();
    } else if (m) position(g.el, m);
    delete g.el.dataset.r;
  }
  if (g.kind === "resize") {
    const m = n.items.get(g.id);
    if (m && !cancelled) {
      n.doc.transact(() => {
        m.set("w", Math.round(parseFloat(g.el.style.width)));
        if (g.image) m.set("h", Math.round(parseFloat(g.el.style.height)));
      });
      n.endStep();
    } else if (m) position(g.el, m);
  }
}

surface.addEventListener("pointerdown", (e) => {
  if (!note) return;
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pointers.size === 2) {
    const first = gesture;
    if (first?.kind === "move") {
      // Two fingers that started on an item rotate it (the move is undone).
      const m = note.items.get(first.id);
      if (m) position(first.el, m);
      gesture = { kind: "twist", id: first.id, el: first.el, a0: pinchState().angle, r0: rotationOf(m) };
      dragging = first.id;
      return;
    }
    // Otherwise two fingers pan and zoom the canvas.
    endGesture(true);
    const { mid, dist } = pinchState();
    gesture = { kind: "pinch", d0: dist, s0: view.s, anchor: toCanvas(mid.x, mid.y) };
    return;
  }
  if (pointers.size > 2) return;

  const target = e.target as HTMLElement;
  // Inside the text being edited: let the browser handle caret and selection.
  if (target instanceof HTMLTextAreaElement && document.activeElement === target) return;

  surface.setPointerCapture(e.pointerId);
  if (e.button === 1 || spaceHeld) {
    e.preventDefault();
    return startPan(e);
  }
  if (e.button !== 0) return;

  if (tools.tool !== "select") {
    e.preventDefault();
    gesture = { kind: "ink" };
    inkDown(toCanvas(e.clientX, e.clientY));
    return;
  }

  const itemEl = target.closest<HTMLDivElement>(".item");
  if (!itemEl) {
    select(null);
    (document.activeElement as HTMLElement | null)?.blur();
    return startPan(e);
  }
  e.preventDefault(); // no focus or text selection while dragging
  const id = itemEl.dataset.id!;
  if (document.activeElement !== textareaOf(id)) (document.activeElement as HTMLElement | null)?.blur();
  select(id);
  const start = toCanvas(e.clientX, e.clientY);
  dragging = id;
  if (target.classList.contains("rotate")) {
    const b = itemEl.getBoundingClientRect();
    const cx = b.left + b.width / 2;
    const cy = b.top + b.height / 2;
    const r0 = rotationOf(note.items.get(id));
    gesture = { kind: "rotate", id, el: itemEl, cx, cy, a0: Math.atan2(e.clientY - cy, e.clientX - cx), r0 };
    return;
  }
  gesture = target.classList.contains("handle")
    ? {
        kind: "resize",
        id,
        el: itemEl,
        start,
        ow: itemEl.offsetWidth,
        oh: itemEl.offsetHeight,
        image: itemEl.classList.contains("image"),
        rad: (rotationOf(note.items.get(id)) * Math.PI) / 180,
      }
    : { kind: "move", id, el: itemEl, start, ox: itemEl.offsetLeft, oy: itemEl.offsetTop, moved: false };
});

surface.addEventListener("pointermove", (e) => {
  if (pointers.has(e.pointerId)) pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  const g = gesture;
  if (!g) return;
  if (g.kind === "pinch") {
    if (pointers.size < 2) return;
    const { mid, dist } = pinchState();
    const r = surface.getBoundingClientRect();
    view.s = Math.min(8, Math.max(0.1, (g.s0 * dist) / g.d0));
    view.x = mid.x - r.left - g.anchor.x * view.s;
    view.y = mid.y - r.top - g.anchor.y * view.s;
    return applyView();
  }
  if (g.kind === "twist") {
    if (pointers.size < 2) return;
    const r = snapAngle(g.r0 + deg(pinchState().angle - g.a0));
    g.el.dataset.r = String(r);
    g.el.style.transform = `rotate(${r}deg)`;
    return;
  }
  if (g.kind === "rotate") {
    const a = Math.atan2(e.clientY - g.cy, e.clientX - g.cx);
    const r = snapAngle(g.r0 + deg(a - g.a0), e.shiftKey ? 15 : 0);
    g.el.dataset.r = String(r);
    g.el.style.transform = `rotate(${r}deg)`;
    return;
  }
  if (g.kind === "pan") {
    view.x = g.vx + e.clientX - g.sx;
    view.y = g.vy + e.clientY - g.sy;
    return applyView();
  }
  const p = toCanvas(e.clientX, e.clientY);
  if (g.kind === "ink") return inkMove(p, view.s);
  if (g.kind === "move") {
    const dx = p.x - g.start.x;
    const dy = p.y - g.start.y;
    if (!g.moved && Math.hypot(dx, dy) * view.s < 3) return; // still a click
    g.moved = true;
    g.el.style.left = `${g.ox + dx}px`;
    g.el.style.top = `${g.oy + dy}px`;
  }
  if (g.kind === "resize") {
    // Measure the drag along the item's own (possibly rotated) axes.
    const dx = p.x - g.start.x;
    const dy = p.y - g.start.y;
    const along = dx * Math.cos(g.rad) + dy * Math.sin(g.rad);
    const across = -dx * Math.sin(g.rad) + dy * Math.cos(g.rad);
    const w = Math.max(MIN_W, g.ow + along);
    g.el.style.width = `${w}px`;
    if (g.image) {
      // Images keep their proportions unless Shift is held.
      const h = e.shiftKey ? Math.max(MIN_W, g.oh + across) : (w * g.oh) / g.ow;
      g.el.style.height = `${h}px`;
    } else {
      autosize(g.el.querySelector("textarea")!);
    }
  }
});

function pointerEnd(e: PointerEvent): void {
  if (!pointers.delete(e.pointerId)) return;
  if (gesture?.kind === "pinch") {
    if (pointers.size === 0) gesture = null;
    return;
  }
  if (gesture?.kind === "twist") {
    // First finger up ends the twist; the other is ignored until it lifts too.
    if (pointers.size === 1) endGesture(e.type === "pointercancel");
    return;
  }
  endGesture(e.type === "pointercancel");
}
surface.addEventListener("pointerup", pointerEnd);
surface.addEventListener("pointercancel", pointerEnd);

surface.addEventListener("dblclick", (e) => {
  if (tools.tool !== "select" || (e.target as HTMLElement).closest(".item")) return;
  createText(toCanvas(e.clientX, e.clientY));
});

// Files dropped on the canvas (Tauri's own drop handler is off: dragDropEnabled=false).
surface.addEventListener("dragover", (e) => {
  if (e.dataTransfer?.types.includes("Files")) {
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  }
});
surface.addEventListener("drop", (e) => {
  const files = [...(e.dataTransfer?.files ?? [])];
  if (!files.length) return;
  e.preventDefault();
  void addImages(files, toCanvas(e.clientX, e.clientY));
});

// Trackpad/mouse: scroll pans, Ctrl+scroll (and trackpad pinch) zooms.
surface.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    const unit = e.deltaMode === 1 ? 16 : 1;
    if (e.ctrlKey || e.metaKey) {
      zoomAt(e.clientX, e.clientY, view.s * Math.exp(-e.deltaY * unit * 0.01));
    } else {
      view.x -= e.deltaX * unit;
      view.y -= e.deltaY * unit;
      applyView();
    }
  },
  { passive: false },
);

/* ------------------------------------------------------------- keyboard --- */

export function canvasKey(e: KeyboardEvent): boolean {
  if (e.key === " " && !isTyping()) {
    e.preventDefault(); // or a focused toolbar button would be "clicked" again
    spaceHeld = e.type === "keydown";
    surface.classList.toggle("panning", spaceHeld);
    return true;
  }
  if (e.type !== "keydown") return false;
  if (e.key === "Escape") {
    (document.activeElement as HTMLElement | null)?.blur();
    select(null);
    return true;
  }
  if ((e.key === "Delete" || e.key === "Backspace") && !isTyping() && selected && note) {
    deleteSelected();
    return true;
  }
  return false;
}
