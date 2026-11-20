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
  el.style.zIndex = String(m.get("z") ?? 0);
}

function makeEl(id: string, m: Item): { el: HTMLDivElement; unbind: () => void } {
  const el = document.createElement("div");
  el.className = "item";
  el.dataset.id = id;
  const ta = document.createElement("textarea");
  ta.rows = 1;
  ta.spellcheck = true;
  const handle = document.createElement("div");
  handle.className = "handle";
  el.append(ta, handle);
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
    if (isNew || rec.el.style.width !== oldWidth) autosize(rec.el.querySelector("textarea")!);
  });
  for (const [id, rec] of els) {
    if (seen.has(id)) continue;
    rec.unbind();
    rec.el.remove();
    els.delete(id);
    if (selected === id) selected = null;
  }
}

function select(id: string | null): void {
  selected = id;
  for (const [itemId, rec] of els) rec.el.classList.toggle("selected", itemId === id);
}

function textareaOf(id: string): HTMLTextAreaElement | undefined {
  return els.get(id)?.el.querySelector("textarea") ?? undefined;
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
  | { kind: "resize"; id: string; el: HTMLDivElement; start: Point; ow: number }
  | { kind: "ink" }
  | { kind: "pinch"; d0: number; s0: number; anchor: Point };

const pointers = new Map<number, { x: number; y: number }>();
let gesture: Gesture | null = null;
let spaceHeld = false;

function startPan(e: PointerEvent): void {
  gesture = { kind: "pan", sx: e.clientX, sy: e.clientY, vx: view.x, vy: view.y };
}

function pinchState(): { mid: Point; dist: number } {
  const [a, b] = [...pointers.values()];
  return { mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, dist: Math.hypot(a.x - b.x, a.y - b.y) || 1 };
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
  if (g.kind === "resize") {
    const m = n.items.get(g.id);
    if (m && !cancelled) {
      m.set("w", Math.round(parseFloat(g.el.style.width)));
      n.endStep();
    } else if (m) position(g.el, m);
  }
}

surface.addEventListener("pointerdown", (e) => {
  if (!note) return;
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pointers.size === 2) {
    // Second finger: switch whatever was happening into a pinch.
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
  gesture = target.classList.contains("handle")
    ? { kind: "resize", id, el: itemEl, start, ow: itemEl.offsetWidth }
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
    g.el.style.width = `${Math.max(MIN_W, g.ow + p.x - g.start.x)}px`;
    autosize(g.el.querySelector("textarea")!);
  }
});

function pointerEnd(e: PointerEvent): void {
  if (!pointers.delete(e.pointerId)) return;
  if (gesture?.kind === "pinch") {
    if (pointers.size === 0) gesture = null;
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
    note.items.delete(selected);
    note.endStep();
    return true;
  }
  return false;
}
