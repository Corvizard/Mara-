// Freehand ink as SVG paths; erasing removes whole strokes. Adapted from cavnit.
import type { NoteDoc, Stroke } from "./doc";
import { $, uid } from "./dom";
import { tools } from "./tools";

type Point = { x: number; y: number };

const SVG_NS = "http://www.w3.org/2000/svg";
const svg = $<SVGSVGElement>("ink");
const live = $<SVGPathElement>("ink-live");

let note: NoteDoc | null = null;
let current: Stroke | null = null;
let erasing: Set<string> | null = null;
/** Selected strokes (plan 0011): highlighted, and moved together with selected items. */
let chosen = new Set<string>();

const round = (n: number): number => Math.round(n * 10) / 10;
const strokeColor = (c: string): string => (c === "fg" ? "var(--fg)" : c);

export function pointsToPath(pts: number[]): string {
  if (pts.length < 4) return pts.length ? `M ${pts[0]} ${pts[1]} l 0.01 0.01` : "";
  let d = `M ${pts[0]} ${pts[1]}`;
  for (let i = 2; i < pts.length; i += 2) d += ` L ${pts[i]} ${pts[i + 1]}`;
  return d;
}

function style(p: SVGPathElement, s: Pick<Stroke, "color" | "width">): void {
  p.style.stroke = strokeColor(s.color);
  p.style.strokeWidth = String(s.width);
}

function render(): void {
  for (const el of [...svg.children]) if (el !== live) el.remove();
  if (!note) return;
  const frag = document.createDocumentFragment();
  for (const s of note.strokes.toArray()) {
    if (!s?.points?.length) continue;
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", pointsToPath(s.points));
    style(p, s);
    p.dataset.id = s.id;
    if (chosen.has(s.id)) p.classList.add("selected");
    frag.appendChild(p);
  }
  svg.insertBefore(frag, live); // the in-progress stroke stays on top
}

export function attachInk(n: NoteDoc): void {
  note?.strokes.unobserve(render);
  note = n;
  n.strokes.observe(render);
  render();
}

export function inkDown(p: Point): void {
  if (tools.tool === "erase") {
    erasing = new Set();
    markErase(p);
    return;
  }
  current = { id: uid(), points: [round(p.x), round(p.y)], color: tools.color, width: tools.width };
  style(live, current);
  live.setAttribute("d", pointsToPath(current.points));
}

export function inkMove(p: Point, scale: number): void {
  if (erasing) return markErase(p);
  if (!current) return;
  const n = current.points.length;
  // Drop points that barely moved (on screen): smaller notes, same look.
  if (Math.hypot(p.x - current.points[n - 2], p.y - current.points[n - 1]) * scale < 2) return;
  current.points.push(round(p.x), round(p.y));
  live.setAttribute("d", pointsToPath(current.points));
}

export function inkUp(cancelled: boolean): void {
  if (erasing) {
    if (!cancelled && erasing.size && note) {
      const doomed = erasing;
      const arr = note.strokes;
      note.doc.transact(() => {
        // Delete from the end so earlier indices stay valid.
        const list = arr.toArray();
        for (let i = list.length - 1; i >= 0; i--) if (doomed.has(list[i].id)) arr.delete(i, 1);
      });
      note.endStep();
    }
    erasing = null;
    render();
    return;
  }
  if (current && !cancelled && note) {
    note.strokes.push([current]);
    note.endStep();
  }
  current = null;
  live.setAttribute("d", "");
}

function markErase(p: Point): void {
  if (!note || !erasing) return;
  const radius = Math.max(8, tools.width * 2);
  for (const s of note.strokes.toArray()) {
    if (!s?.points || erasing.has(s.id)) continue;
    if (nearStroke(p, s.points, radius + s.width / 2)) {
      erasing.add(s.id);
      const el = svg.querySelector<SVGPathElement>(`[data-id="${s.id}"]`);
      if (el) el.style.opacity = "0.25"; // feedback before the commit
    }
  }
}

function nearStroke(p: Point, pts: number[], r: number): boolean {
  const r2 = r * r;
  if (pts.length === 2) return (p.x - pts[0]) ** 2 + (p.y - pts[1]) ** 2 <= r2;
  for (let i = 0; i < pts.length - 2; i += 2) {
    if (distToSegSq(p.x, p.y, pts[i], pts[i + 1], pts[i + 2], pts[i + 3]) <= r2) return true;
  }
  return false;
}

function distToSegSq(px: number, py: number, x1: number, y1: number, x2: number, y2: number): number {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len = dx * dx + dy * dy;
  const t = len ? Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / len)) : 0;
  return (px - (x1 + t * dx)) ** 2 + (py - (y1 + t * dy)) ** 2;
}

/* ------------------------------------------------------ selection (plan 0011) --- */

type Box = { x: number; y: number; w: number; h: number };

const pathOf = (id: string): SVGPathElement | null => svg.querySelector<SVGPathElement>(`path[data-id="${CSS.escape(id)}"]`);

/** Highlight these strokes (and only these). */
export function markStrokes(ids: Set<string>): void {
  chosen = new Set(ids);
  for (const p of svg.querySelectorAll<SVGPathElement>("path[data-id]")) p.classList.toggle("selected", chosen.has(p.dataset.id!));
}

/** The topmost stroke within `radius` canvas units of `p` (plus half its width), or null. */
export function strokeAt(p: Point, radius: number): string | null {
  const list = note?.strokes.toArray() ?? [];
  for (let i = list.length - 1; i >= 0; i--) {
    const s = list[i];
    if (s?.points && nearStroke(p, s.points, radius + s.width / 2)) return s.id;
  }
  return null;
}

/** Strokes with at least one point inside the box. */
export function strokesIn(b: Box): string[] {
  const out: string[] = [];
  for (const s of note?.strokes.toArray() ?? []) {
    const pts = s?.points ?? [];
    for (let i = 0; i + 1 < pts.length; i += 2) {
      if (pts[i] >= b.x && pts[i] <= b.x + b.w && pts[i + 1] >= b.y && pts[i + 1] <= b.y + b.h) {
        out.push(s.id);
        break;
      }
    }
  }
  return out;
}

/** Bounds of a stroke, including its width; null if it doesn't exist. */
export function strokeBox(id: string): Box | null {
  const s = note?.strokes.toArray().find((x) => x?.id === id);
  if (!s?.points?.length) return null;
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (let i = 0; i + 1 < s.points.length; i += 2) {
    x0 = Math.min(x0, s.points[i]);
    y0 = Math.min(y0, s.points[i + 1]);
    x1 = Math.max(x1, s.points[i]);
    y1 = Math.max(y1, s.points[i + 1]);
  }
  const h = s.width / 2;
  return { x: x0 - h, y: y0 - h, w: x1 - x0 + 2 * h, h: y1 - y0 + 2 * h };
}

/** Show strokes shifted by (dx, dy) while they are dragged (nothing is saved). */
export function previewStrokes(ids: Iterable<string>, dx: number, dy: number): void {
  for (const id of ids) {
    const p = pathOf(id);
    if (p) p.setAttribute("transform", dx || dy ? `translate(${dx} ${dy})` : "");
  }
}

/** Shift strokes by (dx, dy) in the document. Call inside the caller's transaction, so a
 *  group move is one update and one undo step. */
export function shiftStrokes(ids: Set<string>, dx: number, dy: number): void {
  if (!note || !ids.size) return;
  const arr = note.strokes;
  const list = arr.toArray();
  for (let i = list.length - 1; i >= 0; i--) {
    const s = list[i];
    if (!s || !ids.has(s.id)) continue;
    const points = s.points.map((v, k) => round(v + (k % 2 ? dy : dx)));
    arr.delete(i, 1);
    arr.insert(i, [{ ...s, points }]);
  }
}

/** Show strokes turned `deg` degrees and scaled by `k` around `c` while a selection is
 *  rotated or pinched (nothing saved). */
export function previewRotateStrokes(ids: Iterable<string>, deg: number, c: Point, k = 1): void {
  const t = deg || k !== 1 ? `translate(${c.x} ${c.y}) rotate(${deg}) scale(${k}) translate(${-c.x} ${-c.y})` : "";
  for (const id of ids) {
    const p = pathOf(id);
    if (p) p.setAttribute("transform", t);
  }
}

/** Turn strokes `deg` degrees and scale them by `k` around `c` in the document (plans
 *  0015, 0019); widths scale too. Call inside the caller's transaction. */
export function rotateStrokes(ids: Set<string>, deg: number, c: Point, k = 1): void {
  if (!note || !ids.size || (!deg && k === 1)) return;
  const a = (deg * Math.PI) / 180;
  const cos = Math.cos(a) * k;
  const sin = Math.sin(a) * k;
  const arr = note.strokes;
  const list = arr.toArray();
  for (let i = list.length - 1; i >= 0; i--) {
    const s = list[i];
    if (!s || !ids.has(s.id)) continue;
    const points: number[] = [];
    for (let k = 0; k + 1 < s.points.length; k += 2) {
      const x = s.points[k] - c.x;
      const y = s.points[k + 1] - c.y;
      points.push(round(c.x + x * cos - y * sin), round(c.y + x * sin + y * cos));
    }
    arr.delete(i, 1);
    arr.insert(i, [{ ...s, points, width: Math.max(0.5, round(s.width * k)) }]);
  }
}

/** Delete strokes. Call inside the caller's transaction. */
export function deleteStrokes(ids: Set<string>): void {
  if (!note || !ids.size) return;
  const arr = note.strokes;
  const list = arr.toArray();
  for (let i = list.length - 1; i >= 0; i--) if (list[i] && ids.has(list[i].id)) arr.delete(i, 1);
}

/** A copy of the strokes with these IDs, in drawing order. */
export function strokesById(ids: Set<string>): Stroke[] {
  return (note?.strokes.toArray() ?? []).filter((s) => s && ids.has(s.id)).map((s) => ({ ...s, points: [...s.points] }));
}
