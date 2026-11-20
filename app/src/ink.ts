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
