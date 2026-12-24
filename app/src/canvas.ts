// The canvas (infinite, or a fixed page; plan 0007): pan/zoom, item rendering, select/move/resize, and pointer routing.
// Mechanics adapted from cavnit's controller canvas.
import * as Y from "yjs";
import type { Item, NoteDoc, Page, Stroke } from "./doc";
import { $, isTyping, narrow, toast, uid } from "./dom";
import {
  attachInk,
  deleteStrokes,
  inkDown,
  inkMove,
  inkUp,
  markStrokes,
  previewRotateStrokes,
  previewStrokes,
  rotateStrokes,
  shiftStrokes,
  strokeAt,
  strokeBox,
  strokesById,
  strokesIn,
} from "./ink";
import { plainMarkdown, toggleTask } from "./markdown";
import { editingId, showText, startEditing, stopEditing } from "./textbox";
import { applyStyle, DEFAULT_SIZE, MAX_SIZE, MIN_SIZE, setStyle, styleOf, type TextStyle } from "./textstyle";
import { drawArc, snapBend } from "./arc";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { showAudio } from "./audio";
import { defaultSize, parseLink, showLink, showVideo, togglePlay } from "./links";
import { setTool, tools } from "./tools";
import { nativeMedia, type MediaFile } from "./nativemedia";
import { GRID, gridOn, nextLine, snap } from "./grid";

type Point = { x: number; y: number };

const surface = $("surface");
const world = $("world");
const itemsEl = $("items");
const pageEl = $("page");

const MIN_W = 60;
/** Bend handle: degrees per box width of drag. */
const MAX_TRAVEL_BEND = 360;
const view = { x: 40, y: 40, s: 1 };
let note: NoteDoc | null = null;
let page: Page | null = null; // the open note's page size; null = infinite
/** Selected elements: `i:<item id>` and `s:<stroke id>` (plan 0011). */
const selection = new Set<string>();
const itemKey = (id: string): string => `i:${id}`;
const strokeKey = (id: string): string => `s:${id}`;
const selBox = $("sel-box");
const marqueeEl = $("marquee");
const zoomLabel = $("zoom");
const hint = $("hint");
hint.textContent = window.matchMedia("(pointer: coarse)").matches
  ? "Double-tap to write · choose Draw to sketch · add media"
  : "Double-click to write · D to draw · paste or drop an image or video";
const els = new Map<string, { el: HTMLDivElement; unbind: () => void }>();

/* ------------------------------------------------------------- viewport --- */

function applyView(): void {
  if (page) {
    // Keep part of the page on screen, so it can't be lost by panning or zooming out.
    const keep = (len: number, screen: number, at: number): number => {
      const m = Math.min(100, len, screen / 2);
      return Math.min(screen - m, Math.max(m - len, at));
    };
    view.x = keep(page.w * view.s, surface.clientWidth, view.x);
    view.y = keep(page.h * view.s, surface.clientHeight, view.y);
  }
  world.style.transform = `translate(${view.x}px, ${view.y}px) scale(${view.s})`;
  surface.style.setProperty("--inv", String(1 / view.s));
  zoomLabel.textContent = `${Math.round(view.s * 100)}%`;
}

/* ---------------------------------------------------------- snap guides --- */

const guideX = $("snap-x");
const guideY = $("snap-y");
const onLine = (v: number | undefined): v is number => v !== undefined && Math.abs(v / GRID - Math.round(v / GRID)) < 1e-6;

/** While a drag snaps (plan 0019): a line across the canvas at the canvas x and y the
 *  item's edge landed on, if that is a grid line. No arguments hides both. */
function guides(x?: number, y?: number, free = false): void {
  const on = gridOn() && !free;
  guideX.hidden = !on || !onLine(x);
  guideY.hidden = !on || !onLine(y);
  if (!guideX.hidden) guideX.style.left = `${Math.round(view.x + x! * view.s)}px`;
  if (!guideY.hidden) guideY.style.top = `${Math.round(view.y + y! * view.s)}px`;
}

/** Zoom by `factor` around the middle of the screen (Ctrl+= / Ctrl+-). */
export function zoomBy(factor: number): void {
  const r = surface.getBoundingClientRect();
  zoomAt(r.left + r.width / 2, r.top + r.height / 2, view.s * factor);
}

/** Back to 100%, keeping the middle of the screen where it is (Ctrl+0). */
export function zoomReset(): void {
  zoomBy(1 / view.s);
}

/** Zoom to `percent` (clamped to 10–800%) around the middle of the screen. */
export function zoomTo(percent: number): void {
  zoomBy(percent / 100 / view.s);
}

/** The zoom in percent, as the toolbar shows it. */
export const zoomPercent = (): number => Math.round(view.s * 100);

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

/* ----------------------------------------------------------------- page --- */

export type Box = { x: number; y: number; w: number; h: number };

/** The axis-aligned box around an item drawn at (x, y), size w × h, rotated r degrees
 *  about its centre (CSS's default transform origin). */
function boxOf(x: number, y: number, w: number, h: number, r: number): Box {
  const a = (r * Math.PI) / 180;
  const c = Math.abs(Math.cos(a));
  const s = Math.abs(Math.sin(a));
  const bw = w * c + h * s;
  const bh = w * s + h * c;
  return { x: x + w / 2 - bw / 2, y: y + h / 2 - bh / 2, w: bw, h: bh };
}

/** Where an item at (x, y) must go so its rotated box stays on the page. An item larger
 *  than the page is centred on it. */
function clampItem(x: number, y: number, w: number, h: number, r: number): Point {
  if (!page) return { x, y };
  const b = boxOf(x, y, w, h, r);
  const fit = (at: number, len: number, max: number): number =>
    len >= max ? (max - len) / 2 : Math.min(max - len, Math.max(0, at));
  return { x: x + fit(b.x, b.w, page.w) - b.x, y: y + fit(b.y, b.h, page.h) - b.y };
}

/** Same as clampItem, for an item already on screen (its size comes from layout). */
function clampEl(el: HTMLDivElement, x: number, y: number, r: number): Point {
  return clampItem(x, y, el.offsetWidth, el.offsetHeight, r);
}

function clampPoint(p: Point): Point {
  if (!page) return p;
  return { x: Math.min(page.w, Math.max(0, p.x)), y: Math.min(page.h, Math.max(0, p.y)) };
}

function inside(b: Box): boolean {
  return !page || (b.x > -1 && b.y > -1 && b.x + b.w < page.w + 1 && b.y + b.h < page.h + 1);
}

function elBox(id: string, el: HTMLDivElement): Box {
  const m = note?.items.get(id);
  // Deleted in the same transaction as a stroke change: the strokes observer can run
  // before render() removes the element.
  if (!m) return { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight };
  return boxOf(m.get("x") as number, m.get("y") as number, el.offsetWidth, el.offsetHeight, rotationOf(m));
}

/** Dim items that stick out of the page (left there when the page was made smaller).
 *  All reads first, then all writes: one layout pass. */
function markOutside(): void {
  const out = [...els].map(([id, rec]) => [rec.el, !inside(elBox(id, rec.el))] as const);
  for (const [el, o] of out) el.classList.toggle("outside", o);
}

/** How many items are partly or wholly off the page. */
export function outsideCount(): number {
  return itemsEl.querySelectorAll(".item.outside").length;
}

/** Show the open note's page size (also when it changes on another device). */
function applyPage(): void {
  page = note?.page ?? null;
  surface.classList.toggle("bounded", !!page);
  pageEl.hidden = !page;
  if (page) {
    pageEl.style.width = `${page.w}px`;
    pageEl.style.height = `${page.h}px`;
  }
  markOutside();
  applyView();
}

function onMeta(e: Y.YMapEvent<unknown>): void {
  if (e.keysChanged.has("page")) applyPage();
}

/** Bounds of everything on the canvas, or null if it is empty. */
function contentBounds(): Box | null {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  const add = (b: Box) => {
    x0 = Math.min(x0, b.x);
    y0 = Math.min(y0, b.y);
    x1 = Math.max(x1, b.x + b.w);
    y1 = Math.max(y1, b.y + b.h);
  };
  for (const [id, rec] of els) add(elBox(id, rec.el));
  for (const s of note?.strokes.toArray() ?? []) {
    const pts = s?.points ?? [];
    for (let i = 0; i + 1 < pts.length; i += 2) {
      add({ x: pts[i] - s.width / 2, y: pts[i + 1] - s.width / 2, w: s.width, h: s.width });
    }
  }
  return x0 === Infinity ? null : { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** Zoom and pan so the page (or, on an infinite canvas, all content) fits on screen.
 *  Never zooms in past 100%; an empty infinite canvas gets the default view. */
export function fitView(): void {
  const b = page ? { x: 0, y: 0, ...page } : contentBounds();
  if (!b) {
    Object.assign(view, { x: 40, y: 40, s: 1 });
    return applyView();
  }
  const top = 24;
  const bottom = 72; // clear of the floating toolbar
  const side = 24;
  const sw = surface.clientWidth - 2 * side;
  const sh = surface.clientHeight - top - bottom;
  view.s = Math.max(0.1, Math.min(1, sw / Math.max(1, b.w), sh / Math.max(1, b.h)));
  view.x = side + (sw - b.w * view.s) / 2 - b.x * view.s;
  view.y = top + (sh - b.h * view.s) / 2 - b.y * view.s;
  applyView();
}

/* ------------------------------------------------------------ rendering --- */

function position(el: HTMLDivElement, m: Item): void {
  el.style.left = `${m.get("x")}px`;
  el.style.top = `${m.get("y")}px`;
  el.style.width = `${m.get("w")}px`;
  if (m.get("kind") !== "text") el.style.height = `${m.get("h")}px`;
  // Media (images, videos, links, audio, files) always under text boxes (user,
  // 2026-11-30); `z` orders items within their layer. Drawings are above both.
  const z = (m.get("z") as number | undefined) ?? 0;
  el.style.zIndex = String(m.get("kind") === "text" ? TEXT_LAYER + z : z);
  const r = (m.get("r") as number | undefined) ?? 0;
  el.style.transform = r ? `rotate(${r}deg)` : "";
}

/** Text boxes stack above all media: their z-index starts here. */
const TEXT_LAYER = 1_000_000;

const rotationOf = (m: Item | undefined): number => (m?.get("r") as number | undefined) ?? 0;
const deg = (rad: number): number => (rad * 180) / Math.PI;

/** Normalize to [0, 360) and snap to the nearest quarter turn when within 4°. */
function snapAngle(r: number, step = 0): number {
  let a = ((r % 360) + 360) % 360;
  if (step) a = Math.round(a / step) * step;
  for (const k of [0, 90, 180, 270, 360]) if (Math.abs(a - k) < 4) a = k;
  return (Math.round(a * 10) / 10) % 360;
}

const bendOf = (m: Item | undefined): number => (m?.get("bend") as number | undefined) ?? 0;
/** `.item` padding: a text item's content is this much narrower on each side. */
const PAD = 6;

/** Show a text item on its arc, or straight (plan 0014). `bend` overrides the stored one
 *  while the bend handle is dragged. A bent box is as wide as its arc, except while it
 *  is typed in (straight, at its own width `w`). Redraws only when the arc changed. */
function drawBend(id: string, el: HTMLDivElement, m: Item, bend = bendOf(m)): void {
  el.classList.toggle("bent", !!bend);
  const svg = el.querySelector<SVGSVGElement>("svg.arc");
  if (!svg || !bend) return;
  const text = plainMarkdown((m.get("text") as Y.Text).toString());
  const style = styleOf(m);
  const sig = JSON.stringify([text, style, bend]);
  if (svg.dataset.sig !== sig) {
    svg.dataset.sig = sig;
    svg.dataset.w = String(drawArc(svg, `arc-${id}`, text, style, bend).w);
  }
  const editing = el.classList.contains("editing");
  el.style.width = `${editing ? (m.get("w") as number) : Number(svg.dataset.w) + 2 * PAD}px`;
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
  handle.title = "Resize";
  if (m.get("kind") === "link") {
    // Web link (plan 0016): resizes like an image; its content takes clicks only while
    // the item is selected, so an unselected link drags like anything else.
    handle.title = "Resize (Shift: stretch freely)";
    el.classList.add("link");
    const body = document.createElement("div");
    body.className = "link-body";
    const url = m.get("url") as string;
    showLink(body, url);
    const play = playButton(body);
    // Shown while selected: the original in the system browser (http/https only).
    const open = document.createElement("button");
    open.type = "button";
    open.className = "link-open";
    open.title = "Open in your browser";
    open.textContent = "Open ↗";
    open.addEventListener("click", () => void openUrl(url).catch((e) => toast(`Couldn't open the link: ${e}`)));
    el.append(body, play, open, handle, rotate);
    return { el, unbind: () => {} };
  }
  if (m.get("kind") === "file") {
    // A local file linked by reference (plan 0016): this device resolves it, or shows a
    // card to find it; Open hands it to its own app.
    el.classList.add("link", "file");
    const body = document.createElement("div");
    body.className = "link-body";
    const open = document.createElement("button");
    open.type = "button";
    open.className = "link-open";
    open.title = "Open in its app";
    open.textContent = "Open ↗";
    open.addEventListener("click", () => void invoke("open_file", fileRef(m)).catch((e) => toast(`Couldn't open it: ${e}`)));
    el.append(body, playButton(body), open, handle, rotate);
    const state = { gone: false, local: "" };
    void showFile(m, body, state);
    return {
      el,
      unbind: () => {
        state.gone = true;
        if (state.local) URL.revokeObjectURL(state.local);
      },
    };
  }
  if (m.get("kind") === "audio") {
    // Audio (plan 0017): Mara's own compact player; width resizes, height is fixed.
    el.classList.add("audio");
    const body = document.createElement("div");
    body.className = "audio-body";
    el.append(body, handle, rotate);
    return { el, unbind: playFromNote(m, body, (src) => showAudio(body, src, (m.get("name") as string) || "Audio", m.get("dur") as number | undefined)) };
  }
  if (m.get("kind") === "video") {
    // A video file in the note (plan 0016): a still with a play button, like a YouTube
    // link; it shares the link styles and click rules.
    handle.title = "Resize (Shift: stretch freely)";
    el.classList.add("link", "video");
    const body = document.createElement("div");
    body.className = "link-body";
    el.append(body, playButton(body), handle, rotate);
    return { el, unbind: playFromNote(m, body, (src) => showVideo(body, src)) };
  }
  if (m.get("kind") === "image") {
    handle.title = "Resize (Shift: stretch freely)";
    el.classList.add("image");
    const img = document.createElement("img");
    img.draggable = false;
    img.alt = "";
    img.src = note!.blobUrl(m.get("blob") as string);
    el.append(img, handle, rotate);
    return { el, unbind: () => {} };
  }
  // Markdown, styled (plan 0018); an editor replaces it while the box is typed in.
  const body = document.createElement("div");
  body.className = "text-body";
  const text = m.get("text") as Y.Text;
  showText(body, text.toString());
  shown.set(body, text.toString());
  // Text on an arc (plan 0014): shown instead of the text while not typing.
  const arc = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  arc.classList.add("arc");
  arc.setAttribute("aria-hidden", "true");
  const bend = document.createElement("div");
  bend.className = "bend";
  bend.title = "Bend (Shift: 15° steps)";
  el.append(body, arc, handle, rotate, bend);
  return { el, unbind: () => (editingId() === id ? stopEditing() : undefined) };
}

/** Show a video or audio blob of the note with `show(url)`. Played from a blob: URL, not
 *  mara://: WebKitGTK's media player can't read custom schemes (WebKit bug 146351); one
 *  path on every platform. Returns the unbind function (frees the copy). */
function playFromNote(m: Item, body: HTMLElement, show: (src: string) => void): () => void {
  let local = "";
  let gone = false;
  void fetch(note!.blobUrl(m.get("blob") as string))
    .then((r) => (r.ok ? r.blob() : Promise.reject(new Error(String(r.status)))))
    .then((b) => {
      if (gone) return;
      local = URL.createObjectURL(b);
      show(local);
    })
    .catch(() => {
      body.textContent = "Media unavailable";
      body.classList.add("link-missing");
    });
  return () => {
    gone = true;
    if (local) URL.revokeObjectURL(local);
  };
}

/** The ▶ / ❚❚ button of a selected video (user, 2026-11-30): a click on the video itself
 *  only selects and moves it. Shown only while the body has a player (links.ts). */
function playButton(body: HTMLElement): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "media-play";
  const show = (playing: boolean): void => {
    b.textContent = playing ? "❚❚" : "▶";
    b.title = playing ? "Pause (K)" : "Play (K, or double-click the video)";
  };
  show(false);
  b.addEventListener("click", () => void togglePlay(body));
  // Every way of playing (this button, double-click, K, a video ending) reports here.
  body.addEventListener("playstate", (e) => show((e as CustomEvent<boolean>).detail));
  return b;
}

/** What identifies a linked file to Rust (files.rs). */
function fileRef(m: Item): { fid: string; rel: string | null; size: number } {
  return { fid: m.get("fid") as string, rel: (m.get("rel") as string | undefined) ?? null, size: m.get("size") as number };
}

const MB = (n: number): string => (n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} kB`);

/** Show a linked file: inline if this device has it and it's a small enough image, video
 *  or audio file; otherwise a card (with Locate… when it's missing here). */
async function showFile(m: Item, body: HTMLElement, state: { gone: boolean; local: string }): Promise<void> {
  const name = (m.get("name") as string) || "File";
  const kind = m.get("fkind") as string;
  const card = (note: string, locate: boolean): void => {
    const c = document.createElement("div");
    c.className = "link-card file-card";
    const h = document.createElement("strong");
    h.textContent = name;
    const u = document.createElement("span");
    u.textContent = `${MB(m.get("size") as number)} · ${note}`;
    c.append(h, u);
    if (locate) {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = "Locate…";
      b.addEventListener("click", () =>
        void invoke<boolean>("locate_file", { fid: m.get("fid"), size: m.get("size") })
          .then((found) => {
            if (found) void showFile(m, body, state);
          })
          .catch((e) => toast(String(e))),
      );
      c.append(b);
    }
    body.replaceChildren(c);
  };
  let status: string;
  try {
    status = await invoke<string>("file_status", fileRef(m));
  } catch {
    status = "missing";
  }
  if (state.gone) return;
  if (status === "missing") return card("not on this device", true);
  if (status === "large" || kind === "other") return card(status === "large" ? "too large to show here: Open it" : "Open it in its app", false);
  try {
    const bytes = await invoke<ArrayBuffer>("read_file", fileRef(m));
    if (state.gone) return;
    state.local = URL.createObjectURL(new Blob([bytes]));
  } catch {
    return card("couldn't be read", false);
  }
  if (kind === "image") {
    const img = document.createElement("img");
    img.draggable = false;
    img.alt = "";
    img.src = state.local;
    body.replaceChildren(img);
  } else if (kind === "audio") {
    body.classList.add("audio-body");
    showAudio(body, state.local, name.replace(/\.[^.]+$/, ""));
  } else {
    showVideo(body, state.local);
  }
}

/** Size of a new linked-file item, by kind. */
const FILE_SIZE: Record<string, { w: number; h: number }> = {
  image: { w: 320, h: 240 },
  video: { w: 480, h: 270 },
  audio: { w: 300, h: 56 },
  other: { w: 320, h: 72 },
};

/** Link a file on this device (Rust's file dialog), centred in the view. */
export async function linkLocalFile(): Promise<void> {
  if (!note) return;
  const n = note;
  let f: { fid: string; rel: string | null; name: string; size: number; kind: string } | null;
  try {
    f = await invoke("link_file");
  } catch (e) {
    toast(`Couldn't link the file: ${e}`);
    return;
  }
  if (!f || note !== n) return;
  const { w, h } = FILE_SIZE[f.kind] ?? FILE_SIZE.other;
  const c = viewCenter();
  insertElements([{ kind: "file", x: c.x - w / 2, y: c.y - h / 2, w, h, file: f }], []);
}

/** What each static text view shows, so render() redraws only changed boxes. */
const shown = new WeakMap<HTMLElement, string>();

/** Start typing in a text box, with the caret where it was clicked (`at`, screen point). */
function editText(id: string, at?: Point): void {
  const rec = els.get(id);
  const m = note?.items.get(id);
  if (!rec || !m || m.get("kind") !== "text" || !note) return;
  const body = rec.el.querySelector<HTMLElement>(".text-body")!;
  rec.el.classList.add("editing");
  drawBend(id, rec.el, m); // a bent box edits straight, at its own width
  startEditing(id, body, m.get("text") as Y.Text, note.undo, (to) => {
    // Focus moving to the text controls (plan 0012) isn't leaving: they hand it back.
    if (to?.closest("#text-tools, #tools .swatch, #font-panel, #color-panel")) return;
    finishEditing();
  }, at);
}

/** Leave whatever has focus, ending any text editing (which may outlive its focus while
 *  a toolbar control holds it). */
function leaveFocus(): void {
  finishEditing();
  (document.activeElement as HTMLElement | null)?.blur();
}

/** Stop typing: the box shows its text statically again; an empty box is dropped; the
 *  typing becomes its own undo step. */
export function finishEditing(): void {
  const id = editingId();
  if (!id) return;
  stopEditing();
  const rec = els.get(id);
  const m = note?.items.get(id);
  if (rec) rec.el.classList.remove("editing");
  if (!note || !m) return;
  const body = rec?.el.querySelector<HTMLElement>(".text-body");
  if (body) shown.set(body, (m.get("text") as Y.Text).toString());
  if (rec) drawBend(id, rec.el, m);
  if (!(m.get("text") as Y.Text).toString().trim()) note.items.delete(id);
  note.endStep();
}

/** Tick or untick the checklist box `[ ]` at `pos` in a box that isn't being typed in. */
function tickTask(id: string, pos: number): void {
  const t = note?.items.get(id)?.get("text") as Y.Text | undefined;
  const next = t && toggleTask(t.toString(), pos);
  if (!t || !next || !note) return;
  note.doc.transact(() => {
    t.delete(pos + 1, 1);
    t.insert(pos + 1, next[pos + 1]);
  });
  note.endStep();
}

/** Items being dragged: render() leaves their position to the gesture. */
const dragging = new Set<string>();

function render(): void {
  if (!note) return;
  const seen = new Set<string>();
  let restyledSelected = false;
  note.items.forEach((m, id) => {
    seen.add(id);
    let rec = els.get(id);
    if (!rec) {
      rec = makeEl(id, m);
      els.set(id, rec);
      itemsEl.append(rec.el);
    }
    if (dragging.has(id)) return;
    position(rec.el, m);
    const body = rec.el.querySelector<HTMLElement>(".text-body");
    if (!body) return;
    const style = styleOf(m);
    const sig = JSON.stringify(style);
    const restyled = body.dataset.style !== sig;
    if (restyled) {
      applyStyle(body, style);
      body.dataset.style = sig;
      if (selection.has(itemKey(id))) restyledSelected = true;
    }
    // A box being typed in updates itself; the others redraw when their text changed
    // (undo, sync, a ticked checkbox).
    const value = (m.get("text") as Y.Text).toString();
    if (editingId() !== id && shown.get(body) !== value) {
      showText(body, value);
      shown.set(body, value);
    }
    drawBend(id, rec.el, m);
  });
  let pruned = false;
  for (const [id, rec] of els) {
    if (seen.has(id)) continue;
    rec.unbind();
    rec.el.remove();
    els.delete(id);
    pruned = selection.delete(itemKey(id)) || pruned;
  }
  if (page) markOutside();
  if (pruned || surface.classList.contains("multi")) showSelection();
  else if (restyledSelected) selectionListener();
  updateHint();
}

// A font that finishes loading changes text metrics: refit the boxes (and group box).
document.fonts?.addEventListener("loadingdone", () => {
  for (const [id, rec] of els) {
    // Arcs are sized from text metrics, which the new font changed.
    const svg = rec.el.querySelector<SVGSVGElement>("svg.arc");
    const m = note?.items.get(id);
    if (svg && m && bendOf(m)) {
      delete svg.dataset.sig;
      drawBend(id, rec.el, m);
    }
  }
  if (surface.classList.contains("multi")) showSelection();
});

/** Strokes changed (drawn, erased, moved, synced): drop deleted ones from the selection. */
function onStrokes(): void {
  if (!note) return;
  const live = new Set(note.strokes.toArray().map((s) => s?.id));
  let pruned = false;
  for (const k of selection) if (k.startsWith("s:") && !live.has(k.slice(2))) pruned = selection.delete(k) || pruned;
  if (pruned || surface.classList.contains("multi")) showSelection();
  updateHint();
}

/** The faint "how to start" text on a note with nothing on it. */
function updateHint(): void {
  hint.hidden = !note || note.items.size > 0 || note.strokes.length > 0;
}

/* ------------------------------------------------------------ selection --- */

/** The selection split into item IDs and stroke IDs. */
function selectedParts(): { items: string[]; strokes: Set<string> } {
  const items: string[] = [];
  const strokes = new Set<string>();
  for (const k of selection) {
    if (k.startsWith("i:")) items.push(k.slice(2));
    else strokes.add(k.slice(2));
  }
  return { items, strokes };
}

/** Replace the selection, or add to it. */
function setSelection(keys: Iterable<string>, add = false): void {
  if (!add) selection.clear();
  for (const k of keys) selection.add(k);
  showSelection();
}

function select(id: string | null): void {
  setSelection(id ? [itemKey(id)] : []);
}

/** Show the selection: item outlines, stroke highlights, and a dashed box around a group.
 *  Resize and rotate handles belong to a single selected item only. */
function showSelection(): void {
  const { items, strokes } = selectedParts();
  const on = new Set(items);
  for (const [id, rec] of els) rec.el.classList.toggle("selected", on.has(id));
  markStrokes(strokes);
  const group = selection.size > 1 || strokes.size > 0;
  surface.classList.toggle("multi", group);
  $<HTMLButtonElement>("delete-item").disabled = selection.size === 0;
  drawSelBox(group ? selectionBounds() : null);
  if (!selection.size) selecting = false;
  selectingListener(selecting ? selection.size : 0);
  selectionListener();
}

/* Selecting by touch (plan 0031): a finger on empty canvas pans, so there is no box select.
   Holding an element starts selecting instead; taps then add or remove elements, until
   nothing is selected or the canvas is tapped. */
let selecting = false;
let selectingListener: (count: number) => void = () => {};

/** Called with how many elements are selected by touch; 0 when not selecting. */
export function onSelecting(cb: (count: number) => void): void {
  selectingListener = cb;
}

export function stopSelecting(): void {
  setSelection([]);
}

const HOLD_MS = 450;
/** Finger travel, in screen pixels, that makes a press a drag. */
const HOLD_SLOP = 8;
let hold: { timer: number; x: number; y: number } | null = null;

function cancelHold(): void {
  if (hold) clearTimeout(hold.timer);
  hold = null;
}

function startHold(e: PointerEvent, key: string): void {
  cancelHold();
  const timer = window.setTimeout(() => {
    hold = null;
    if (pointers.size !== 1) return;
    endGesture(true); // the press was not a move or a tap
    leaveFocus();
    selecting = true;
    setSelection([key]);
  }, HOLD_MS);
  hold = { timer, x: e.clientX, y: e.clientY };
}

function union(boxes: (Box | null)[]): Box | null {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const b of boxes) {
    if (!b) continue;
    x0 = Math.min(x0, b.x);
    y0 = Math.min(y0, b.y);
    x1 = Math.max(x1, b.x + b.w);
    y1 = Math.max(y1, b.y + b.h);
  }
  return x0 === Infinity ? null : { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

function selectionBounds(): Box | null {
  const { items, strokes } = selectedParts();
  return union([
    ...items.map((id) => {
      const rec = els.get(id);
      return rec ? elBox(id, rec.el) : null;
    }),
    ...[...strokes].map(strokeBox),
  ]);
}

/** The dashed box around a group selection, optionally shifted while it is dragged. */
function drawSelBox(b: Box | null, dx = 0, dy = 0): void {
  selBox.hidden = !b;
  if (!b) return;
  const pad = 4;
  selBox.style.left = `${b.x + dx - pad}px`;
  selBox.style.top = `${b.y + dy - pad}px`;
  selBox.style.width = `${b.w + 2 * pad}px`;
  selBox.style.height = `${b.h + 2 * pad}px`;
}

/** (dx, dy) adjusted so box `b` moved by it stays on the page (when it fits). */
function keepOnPage(b: Box | null, dx: number, dy: number): Point {
  if (!page || !b) return { x: dx, y: dy };
  const fit = (at: number, len: number, max: number, d: number): number =>
    len > max ? d : Math.min(max - len - at, Math.max(-at, d));
  return { x: fit(b.x, b.w, page.w, dx), y: fit(b.y, b.h, page.h, dy) };
}

/** Delete everything selected (Delete key, or the toolbar button on touch screens). */
export function deleteSelected(): void {
  if (!selection.size || !note) return;
  const n = note;
  const { items, strokes } = selectedParts();
  n.doc.transact(() => {
    for (const id of items) n.items.delete(id);
    deleteStrokes(strokes);
  });
  n.endStep();
  setSelection([]);
}

/* ---------------------------------------------- text styling (plan 0012) --- */

let selectionListener: () => void = () => {};

/** Called when the selection, or the style of a selected item, may have changed. */
export function onSelectionChange(cb: () => void): void {
  selectionListener = cb;
}

/** The selected text boxes, when the selection is only text boxes; otherwise null. */
export function selectedTexts(): Item[] | null {
  if (!note || !selection.size) return null;
  const { items, strokes } = selectedParts();
  if (strokes.size) return null;
  const list = items.map((id) => note!.items.get(id));
  return list.every((m) => m?.get("kind") === "text") ? (list as Item[]) : null;
}

/** Apply a style change to every selected text box, as one undo step. */
export function styleSelection(change: TextStyle): void {
  const list = selectedTexts();
  if (!note || !list) return;
  note.doc.transact(() => {
    for (const m of list) setStyle(m, change);
  });
  note.endStep();
}

/** Select every item and stroke (Ctrl+A). */
export function selectAll(): void {
  if (!note) return;
  const strokes = note.strokes.toArray().filter(Boolean);
  setSelection([...[...note.items.keys()].map(itemKey), ...strokes.map((s) => strokeKey(s.id))]);
}

/** Move the selection by (dx, dy) canvas units (arrow keys). The caller ends the undo step. */
function nudge(dx: number, dy: number): void {
  if (!note || !selection.size) return;
  const n = note;
  const d = keepOnPage(selectionBounds(), dx, dy);
  if (!d.x && !d.y) return;
  const { items, strokes } = selectedParts();
  n.doc.transact(() => {
    for (const id of items) {
      const m = n.items.get(id);
      if (!m) continue;
      m.set("x", Math.round((m.get("x") as number) + d.x));
      m.set("y", Math.round((m.get("y") as number) + d.y));
    }
    shiftStrokes(strokes, d.x, d.y);
  });
  showSelection();
}

/** Items whose box overlaps `b` (box select). */
function itemsIn(b: Box): string[] {
  const out: string[] = [];
  for (const [id, rec] of els) {
    const e = elBox(id, rec.el);
    if (e.x < b.x + b.w && e.x + e.w > b.x && e.y < b.y + b.h && e.y + e.h > b.y) out.push(id);
  }
  return out;
}

/* ------------------------------------------------------ export (plan 0019) --- */

/** What export needs: the open note, its items with their drawn (rotated) boxes, and the
 *  area to export: the page, or everything plus a margin (null when the note is empty).
 *  Ends typing first, so the text box shows as it is saved. */
export function exportLayout(): { note: NoteDoc; items: { m: Item; box: Box }[]; area: Box | null } | null {
  if (!note) return null;
  const n = note;
  finishEditing();
  const items = [...els].flatMap(([id, rec]) => {
    const m = n.items.get(id);
    return m ? [{ m, box: elBox(id, rec.el) }] : [];
  });
  const c = contentBounds();
  const margin = 40;
  const area = page ? { x: 0, y: 0, ...page } : c && { x: c.x - margin, y: c.y - margin, w: c.w + 2 * margin, h: c.h + 2 * margin };
  return { note: n, items, area };
}

/* ---------------------------------------------- clipboard support (plan 0011) --- */

/** What a new element looks like before it gets an ID (paste, duplicate, text paste). */
export interface NewItem {
  kind: string;
  x: number;
  y: number;
  w: number;
  /** Images: their height. Text: the rendered height, used only for placing a group. */
  h: number;
  r?: number;
  text?: string;
  /** Text: its style keys (plan 0012). */
  style?: TextStyle;
  blob?: string;
  /** Links (plan 0016): the URL. */
  url?: string;
  /** Linked local files (plan 0016): the reference (no path; files.rs resolves it). */
  file?: { fid: string; rel: string | null; name: string; size: number; kind: string };
  /** Audio (plan 0017): its label, and a recording's length in seconds. */
  name?: string;
  dur?: number;
}

export const currentNote = (): NoteDoc | null => note;

/** The selection as data, items in stacking order, for copying. */
export function selectedForCopy(): { note: NoteDoc; items: NewItem[]; strokes: Stroke[] } | null {
  if (!note || !selection.size) return null;
  const n = note;
  const { items, strokes } = selectedParts();
  const list = items
    .map((id) => ({ m: n.items.get(id), h: els.get(id)?.el.offsetHeight ?? 34 }))
    .filter((x): x is { m: Item; h: number } => !!x.m)
    .sort((a, b) => ((a.m.get("z") as number) ?? 0) - ((b.m.get("z") as number) ?? 0))
    .map(({ m, h }): NewItem => {
      const kind = m.get("kind") as string;
      return {
        kind,
        x: m.get("x") as number,
        y: m.get("y") as number,
        w: m.get("w") as number,
        h: kind === "text" ? h : (m.get("h") as number),
        r: rotationOf(m),
        text: kind === "text" ? (m.get("text") as Y.Text).toString() : undefined,
        style: kind === "text" ? styleOf(m) : undefined,
        blob: kind === "image" || kind === "video" || kind === "audio" ? (m.get("blob") as string) : undefined,
        name: kind === "audio" ? (m.get("name") as string | undefined) : undefined,
        dur: kind === "audio" ? (m.get("dur") as number | undefined) : undefined,
        file:
          kind === "file"
            ? { ...fileRef(m), name: m.get("name") as string, kind: m.get("fkind") as string }
            : undefined,
        url: kind === "link" ? (m.get("url") as string) : undefined,
      };
    });
  return { note: n, items: list, strokes: strokesById(strokes) };
}

/** Bounds of elements that aren't on the canvas yet. */
export function boundsOf(items: NewItem[], strokes: Stroke[]): Box | null {
  return union([
    ...items.map((it) => boxOf(it.x, it.y, it.w, it.h, it.r ?? 0)),
    ...strokes.map((s) => {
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
      return x0 === Infinity ? null : { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    }),
  ]);
}

/** Add positioned items and strokes as one undo step, shifted together to stay on the
 *  page. They get new IDs, land on top, and become the selection. */
export function insertElements(items: NewItem[], strokes: Stroke[]): void {
  if (!note || (!items.length && !strokes.length)) return;
  const n = note;
  const d = keepOnPage(boundsOf(items, strokes), 0, 0);
  const keys: string[] = [];
  n.doc.transact(() => {
    for (const it of items) {
      const id = uid();
      const m = new Y.Map<unknown>();
      m.set("kind", it.kind);
      m.set("x", Math.round(it.x + d.x));
      m.set("y", Math.round(it.y + d.y));
      m.set("w", Math.round(it.w));
      if (it.kind === "image" || it.kind === "video" || it.kind === "audio") {
        m.set("h", Math.round(it.h));
        m.set("blob", it.blob);
      }
      if (it.kind === "audio" && it.name) m.set("name", it.name);
      if (it.kind === "audio" && it.dur) m.set("dur", it.dur);
      if (it.kind === "file" && it.file) {
        m.set("h", Math.round(it.h));
        m.set("fid", it.file.fid);
        if (it.file.rel) m.set("rel", it.file.rel);
        m.set("name", it.file.name);
        m.set("size", it.file.size);
        m.set("fkind", it.file.kind);
      }
      if (it.kind === "link") {
        m.set("h", Math.round(it.h));
        m.set("url", it.url);
      }
      if (it.r) m.set("r", it.r);
      if (it.kind === "text") m.set("text", new Y.Text(it.text ?? ""));
      m.set("z", n.nextZ());
      n.items.set(id, m);
      // After set: a Y.Map can only be read (setStyle compares) once it is in the doc.
      if (it.kind === "text" && it.style) setStyle(m, it.style);
      keys.push(itemKey(id));
    }
    if (strokes.length) {
      const fresh = strokes.map((s) => ({
        ...s,
        id: uid(),
        points: s.points.map((v, k) => Math.round((v + (k % 2 ? d.y : d.x)) * 10) / 10),
      }));
      n.strokes.push(fresh);
      keys.push(...fresh.map((s) => strokeKey(s.id)));
    }
  });
  n.endStep();
  setSelection(keys);
}

/** Add a web link (plan 0016) centred at `at` (default: the middle of the view). Returns
 *  false if `text` isn't a single http(s) URL. */
export function addLink(text: string, at?: Point): boolean {
  const url = parseLink(text);
  if (!url || !note) return false;
  const p = at ?? viewCenter();
  const { w, h } = defaultSize(url);
  insertElements([{ kind: "link", url, x: p.x - w / 2, y: p.y - h / 2, w, h }], []);
  return true;
}

// Back online: links that fell back to their card try again.
addEventListener("online", () => {
  for (const [id, rec] of els) {
    const body = rec.el.querySelector<HTMLElement>(".link-body[data-fallback]");
    const url = note?.items.get(id)?.get("url");
    if (body && typeof url === "string") showLink(body, url);
  }
});


const MAX_IMAGE = 480; // largest side of a newly placed image or video, in canvas units
/** Videos are copied into the note (user, 2026-11-29), so keep them reasonable: the bytes
 *  travel over IPC (as JSON on Android) and through sync. */
const MAX_VIDEO_MB = 100;
/** Size of a new audio player, in canvas units. */
const AUDIO_W = 300;
const AUDIO_H = 56;

/** Place images and videos (from paste, drop or the Media button) at `p`, cascading if
 *  several. Both are stored in the note as blobs. */
export async function addMedia(files: Iterable<MediaFile>, at?: Point, seconds?: number): Promise<void> {
  if (!note) return;
  const n = note;
  let p = at ?? viewCenter();
  for (const file of files) {
    let blob: string;
    let size: { w: number; h: number };
    const video = file.type.startsWith("video/");
    const audio = file.type.startsWith("audio/");
    if ((video || audio) && file.size > MAX_VIDEO_MB * 1e6) {
      toast(`${file.name || "That file"} is over ${MAX_VIDEO_MB} MB; link it instead`);
      continue;
    }
    try {
      // Read the file exactly once, right away: Android grants only short-lived access
      // to a picked photo, so a second read fails (NotReadableError).
      const bytes = new Uint8Array(await file.arrayBuffer());
      const data = new Blob([bytes], { type: file.type });
      size = audio ? { w: AUDIO_W, h: AUDIO_H } : video ? await videoSize(data) : await naturalSize(data);
      blob = await n.addBlob(bytes);
    } catch (e) {
      toast(`Couldn't add ${file.name || "that file"}: ${e}`);
      continue;
    }
    if (note !== n) return; // switched notes meanwhile
    let scale = audio ? 1 : Math.min(1, MAX_IMAGE / Math.max(size.w, size.h));
    if (page) scale = Math.min(scale, page.w / size.w, page.h / size.h);
    const w = Math.max(1, Math.round(size.w * scale));
    const h = Math.max(1, Math.round(size.h * scale));
    const at = clampItem(p.x - w / 2, p.y - h / 2, w, h, 0);
    const id = uid();
    n.doc.transact(() => {
      const m = new Y.Map<unknown>();
      m.set("kind", audio ? "audio" : video ? "video" : "image");
      m.set("blob", blob);
      if (audio) m.set("name", file.name.replace(/\.[^.]+$/, "") || "Audio");
      // A recording's length (its file doesn't say); players fall back to it.
      if (audio && seconds) m.set("dur", Math.round(seconds * 10) / 10);
      m.set("x", Math.round(at.x));
      m.set("y", Math.round(at.y));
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

/** Pixel size of video bytes, from their metadata (decoded locally). */
async function videoSize(data: Blob): Promise<{ w: number; h: number }> {
  const url = URL.createObjectURL(data);
  try {
    const v = document.createElement("video");
    v.preload = "metadata";
    v.muted = true;
    await new Promise<void>((ok, fail) => {
      v.onloadedmetadata = () => ok();
      v.onerror = () => fail(new Error("not a playable video"));
      v.src = url;
    });
    return { w: v.videoWidth || 16, h: v.videoHeight || 9 };
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Where a pointer draws: new ink stays on the page (erasing can reach anything). */
function inkPoint(e: PointerEvent): Point {
  const p = toCanvas(e.clientX, e.clientY);
  return tools.tool === "draw" ? clampPoint(p) : p;
}

export function viewCenter(): Point {
  const r = surface.getBoundingClientRect();
  return toCanvas(r.left + r.width / 2, r.top + r.height / 2);
}

/** Default width of a new text box; its text wraps there. */
const TEXT_W = 240;

/** A new text box, ready to type. `p` is the middle of its first line (double-click), or
 *  with `width` its top-left corner (the Text tool: click, or drag out the width). */
function createText(p: Point, width?: number): void {
  if (!note) return;
  const n = note;
  const id = uid();
  const w = Math.min(width ?? TEXT_W, page?.w ?? Infinity);
  const top = width === undefined ? p.y - 14 : p.y;
  const at = clampItem(snap(p.x), snap(top), w, 34, 0); // 34 = one line of text
  n.doc.transact(() => {
    const m = new Y.Map<unknown>();
    m.set("kind", "text");
    m.set("x", Math.round(at.x));
    m.set("y", Math.round(at.y));
    m.set("w", w);
    m.set("z", n.nextZ());
    m.set("text", new Y.Text());
    n.items.set(id, m);
  });
  n.endStep();
  select(id);
  editText(id);
}

/** Show a note on the canvas (replacing the previous one). */
export function attachCanvas(n: NoteDoc): void {
  finishEditing();
  note?.items.unobserveDeep(render);
  note?.meta.unobserve(onMeta);
  for (const rec of els.values()) {
    rec.unbind();
    rec.el.remove();
  }
  els.clear();
  note?.strokes.unobserve(onStrokes);
  selection.clear();
  cancelHold();
  note = n;
  n.items.observeDeep(render);
  n.strokes.observe(onStrokes);
  n.meta.observe(onMeta);
  page = n.page;
  render();
  attachInk(n);
  showSelection();
  updateHint();
  Object.assign(view, { x: 40, y: 40, s: 1 });
  applyPage();
  // Phones show little of a canvas made on a desktop: start with everything in view.
  if (narrow()) fitView();
}

/* -------------------------------------------------------------- pointers --- */
/** Scale from two fingers' distance. Within a small dead zone a twist doesn't resize;
 *  once past it the scale follows the fingers, within [lo, hi]. */
type Pinch = { d0: number; k: number; active: boolean; lo: number; hi: number };

type Gesture =
  /** `tap`: what a press that never becomes a drag does (selecting by touch). */
  | { kind: "pan"; sx: number; sy: number; vx: number; vy: number; tap?: () => void }
  | { kind: "move"; id: string; el: HTMLDivElement; start: Point; ox: number; oy: number; moved: boolean }
  | { kind: "resize"; id: string; el: HTMLDivElement; start: Point; ow: number; oh: number; image: boolean; rad: number }
  | { kind: "ink" }
  | { kind: "pinch"; d0: number; s0: number; anchor: Point }
  /** Rotate handle: angle of the pointer around the item's centre. */
  | { kind: "rotate"; id: string; el: HTMLDivElement; cx: number; cy: number; a0: number; r0: number }
  /** Bend handle (plan 0014): dragging up or down along the item's own axis bends it. */
  | { kind: "bend"; id: string; el: HTMLDivElement; start: Point; b0: number; rad: number; k: number }
  /** A group selection turned by its rotate handle, or by two fingers (plan 0015). */
  | {
      kind: "turn";
      parts: { id: string; el: HTMLDivElement; cx: number; cy: number; w: number; h: number; r0: number }[];
      strokes: Set<string>;
      /** Centre of the selection, in canvas and in screen coordinates. */
      pivot: Point;
      scr: Point;
      a0: number;
      twist: boolean;
      deg: number;
      /** Two-finger pinch (plan 0019): start distance, scale and its limits. */
      pinch: Pinch;
    }
  /** Two fingers that started on an item: their angle turns it, their distance scales it
   *  (plan 0019). */
  | { kind: "twist"; id: string; el: HTMLDivElement; a0: number; r0: number; pinch: Pinch }
  /** Several elements (or a stroke) dragged together (plan 0011). */
  | {
      kind: "group";
      start: Point;
      parts: { id: string; el: HTMLDivElement; ox: number; oy: number }[];
      strokes: Set<string>;
      bounds: Box | null;
      dx: number;
      dy: number;
      moved: boolean;
      /** Selecting by touch: a tap takes this element out of the selection. */
      tapOut?: string;
    }
  /** Mouse drag on empty canvas: a selection box. `base` stays selected (Shift). */
  | { kind: "marquee"; start: Point; base: Set<string> }
  /** Text tool (plan 0026): a click places a box, a drag sets its width. */
  | { kind: "place"; start: Point; end: Point };

const pointers = new Map<number, { x: number; y: number }>();
let gesture: Gesture | null = null;
let spaceHeld = false;

function startPan(e: PointerEvent, tap?: () => void): void {
  gesture = { kind: "pan", sx: e.clientX, sy: e.clientY, vx: view.x, vy: view.y, tap };
}

function pinchState(): { mid: Point; dist: number; angle: number } {
  const [a, b] = [...pointers.values()];
  return {
    mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
    dist: Math.hypot(a.x - b.x, a.y - b.y) || 1,
    angle: Math.atan2(b.y - a.y, b.x - a.x),
  };
}

/** Largest side a pinch may grow an item to, in canvas units. */
const MAX_SIDE = 10_000;
/** A pinch smaller than this (5 %) doesn't resize, so a twist alone only turns. */
const PINCH_DEAD = 0.05;

/** How far an item may be scaled: text between MIN_SIZE and MAX_SIZE, nothing narrower
 *  than MIN_W or larger than MAX_SIDE. */
function scaleRange(m: Item, el: HTMLDivElement): [number, number] {
  const w = el.offsetWidth || 1;
  const h = el.offsetHeight || 1;
  if (m.get("kind") === "text") {
    const size = styleOf(m).size ?? DEFAULT_SIZE;
    return [Math.max(MIN_SIZE / size, MIN_W / w), Math.min(MAX_SIZE / size, MAX_SIDE / w)];
  }
  return [MIN_W / Math.min(w, h), MAX_SIDE / Math.max(w, h)];
}

function startPinch(lo: number, hi: number): Pinch {
  return { d0: pinchState().dist, k: 1, active: false, lo: Math.min(lo, 1), hi: Math.max(hi, 1) };
}

/** The pinch's scale for the fingers' current distance. */
function pinchScale(p: Pinch): number {
  const raw = pinchState().dist / p.d0;
  if (!p.active && Math.abs(raw - 1) < PINCH_DEAD) return 1;
  p.active = true;
  p.k = Math.min(p.hi, Math.max(p.lo, raw));
  return p.k;
}

/** Scale an item by `k` (plan 0019), keeping its centre at (cx, cy): media keep their
 *  proportions, text scales its width and font size together so lines break the same.
 *  `w`, `h` are its drawn size. Call inside the caller's transaction. */
function scaleItem(m: Item, k: number, cx: number, cy: number, w: number, h: number): void {
  if (m.get("kind") === "text") {
    const size = styleOf(m).size ?? DEFAULT_SIZE;
    const next = Math.min(MAX_SIZE, Math.max(MIN_SIZE, Math.round(size * k)));
    k = next / size; // the size is whole: the width follows it exactly
    setStyle(m, { size: next });
  } else m.set("h", Math.round((m.get("h") as number) * k));
  m.set("w", Math.max(MIN_W, Math.round((m.get("w") as number) * k)));
  const at = clampItem(cx - (w * k) / 2, cy - (h * k) / 2, w * k, h * k, rotationOf(m));
  m.set("x", Math.round(at.x));
  m.set("y", Math.round(at.y));
}

/** Start turning the selection: from the pointer's angle around its centre (handle), or
 *  from the two fingers' angle (twist), which also scales it. */
function startTurn(at: Point | null): Gesture | null {
  const b = selectionBounds();
  if (!b || !note) return null;
  const n = note;
  const { items, strokes } = selectedParts();
  const parts = items.flatMap((id) => {
    const rec = els.get(id);
    const m = n.items.get(id);
    if (!rec || !m) return [];
    const w = rec.el.offsetWidth;
    const h = rec.el.offsetHeight;
    return [{ id, el: rec.el, cx: (m.get("x") as number) + w / 2, cy: (m.get("y") as number) + h / 2, w, h, r0: rotationOf(m) }];
  });
  for (const p of parts) dragging.add(p.id);
  const r = selBox.getBoundingClientRect();
  const scr = { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  const a0 = at ? Math.atan2(at.y - scr.y, at.x - scr.x) : pinchState().angle;
  // The whole group scales by one factor, so its limits are the tightest of its items'.
  let lo = 0.1;
  let hi = 10;
  for (const p of parts) {
    const [l, h] = scaleRange(n.items.get(p.id)!, p.el);
    lo = Math.max(lo, l);
    hi = Math.min(hi, h);
  }
  const pinch = at || lo > hi ? { d0: 1, k: 1, active: false, lo: 1, hi: 1 } : startPinch(lo, hi);
  return { kind: "turn", parts, strokes, pivot: { x: b.x + b.w / 2, y: b.y + b.h / 2 }, scr, a0, twist: !at, deg: 0, pinch };
}

/** Where a point at (x, y) lands when turned `deg` degrees around `c`. */
function turned(x: number, y: number, c: Point, deg: number): Point {
  const a = (deg * Math.PI) / 180;
  const dx = x - c.x;
  const dy = y - c.y;
  return { x: c.x + dx * Math.cos(a) - dy * Math.sin(a), y: c.y + dx * Math.sin(a) + dy * Math.cos(a) };
}

/** Where a point at (x, y) lands when turned `deg` degrees and scaled by `k` around `c`. */
function turnedScaled(x: number, y: number, c: Point, deg: number, k: number): Point {
  const t = turned(x, y, c, deg);
  return { x: c.x + (t.x - c.x) * k, y: c.y + (t.y - c.y) * k };
}

/** Show the selection turned and scaled (nothing saved until the gesture ends). */
function previewTurn(g: Extract<Gesture, { kind: "turn" }>, deg: number): void {
  g.deg = deg;
  const k = g.pinch.k;
  for (const p of g.parts) {
    const c = turnedScaled(p.cx, p.cy, g.pivot, deg, k);
    p.el.style.left = `${c.x - p.w / 2}px`;
    p.el.style.top = `${c.y - p.h / 2}px`;
    p.el.style.transform = transformOf(p.r0 + deg, k);
  }
  previewRotateStrokes(g.strokes, deg, g.pivot, k);
  selBox.style.transform = transformOf(deg, k);
}

/** CSS transform for a preview turned `r` degrees and scaled by `k`. */
function transformOf(r: number, k: number): string {
  return [r % 360 ? `rotate(${r}deg)` : "", k !== 1 ? `scale(${k})` : ""].join(" ").trim();
}

function endGesture(cancelled: boolean): void {
  const g = gesture;
  gesture = null;
  dragging.clear();
  guides();
  if (!g || !note) return;
  const n = note;
  if (g.kind === "ink") inkUp(cancelled);
  if (g.kind === "pan" && !cancelled) g.tap?.();
  if (g.kind === "marquee" || g.kind === "place") marqueeEl.hidden = true;
  if (g.kind === "place" && !cancelled) {
    const w = Math.abs(g.end.x - g.start.x);
    // A click (or a tiny drag) gets the default width; one box, then back to Select.
    if (w * view.s < 8) createText(g.start, TEXT_W);
    else createText({ x: Math.min(g.start.x, g.end.x), y: Math.min(g.start.y, g.end.y) }, Math.max(MIN_W, w));
    setTool("select");
  }
  if (g.kind === "group") {
    previewStrokes(g.strokes, 0, 0);
    const dx = Math.round(g.dx);
    const dy = Math.round(g.dy);
    if (g.moved && !cancelled && (dx || dy)) {
      // One transaction: one saved update and one undo step for the whole group. The
      // group keeps its stacking order and lands on top.
      const order = g.parts
        .map((p) => ({ p, m: n.items.get(p.id) }))
        .filter((x): x is { p: (typeof g.parts)[number]; m: Item } => !!x.m)
        .sort((a, b) => ((a.m.get("z") as number) ?? 0) - ((b.m.get("z") as number) ?? 0));
      n.doc.transact(() => {
        for (const { m } of order) {
          m.set("x", (m.get("x") as number) + dx);
          m.set("y", (m.get("y") as number) + dy);
          m.set("z", n.nextZ());
        }
        shiftStrokes(g.strokes, dx, dy);
      });
      n.endStep();
    } else {
      for (const p of g.parts) {
        const m = n.items.get(p.id);
        if (m) position(p.el, m);
      }
      if (g.tapOut && !g.moved && !cancelled) selection.delete(g.tapOut);
    }
    showSelection();
  }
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
      if (!g.moved) editText(g.id, lastUp); // a click (no drag) edits the text
    }
  }
  if (g.kind === "turn") {
    previewRotateStrokes(g.strokes, 0, g.pivot);
    selBox.style.transform = "";
    const k = g.pinch.k;
    if (!cancelled && (g.deg || k !== 1)) {
      // One transaction: one saved update and one undo step for everything turned.
      n.doc.transact(() => {
        for (const p of g.parts) {
          const m = n.items.get(p.id);
          if (!m) continue;
          const c = turnedScaled(p.cx, p.cy, g.pivot, g.deg, k);
          m.set("r", snapAngle(p.r0 + g.deg));
          if (k !== 1) scaleItem(m, k, c.x, c.y, p.w, p.h);
          else {
            m.set("x", Math.round(c.x - p.w / 2));
            m.set("y", Math.round(c.y - p.h / 2));
          }
        }
        rotateStrokes(g.strokes, g.deg, g.pivot, k);
      });
      n.endStep();
    }
    render(); // back to the stored positions if nothing changed
    showSelection();
  }
  if (g.kind === "twist") {
    const m = n.items.get(g.id);
    const r = parseFloat(g.el.dataset.r ?? "");
    delete g.el.dataset.r;
    const k = g.pinch.k;
    if (m && !cancelled && ((!Number.isNaN(r) && r !== rotationOf(m)) || k !== 1)) {
      const w = g.el.offsetWidth;
      const h = g.el.offsetHeight;
      const cx = (m.get("x") as number) + w / 2;
      const cy = (m.get("y") as number) + h / 2;
      n.doc.transact(() => {
        if (!Number.isNaN(r)) m.set("r", r);
        if (k !== 1) scaleItem(m, k, cx, cy, w, h);
        else {
          const at = clampEl(g.el, m.get("x") as number, m.get("y") as number, rotationOf(m));
          m.set("x", Math.round(at.x));
          m.set("y", Math.round(at.y));
        }
      });
      n.endStep();
    }
    if (m) position(g.el, m);
    if (m) drawBend(g.id, g.el, m);
  }
  if (g.kind === "rotate") {
    const m = n.items.get(g.id);
    const r = parseFloat(g.el.dataset.r ?? "");
    if (m && !cancelled && !Number.isNaN(r) && r !== rotationOf(m)) {
      const at = clampEl(g.el, m.get("x") as number, m.get("y") as number, r);
      n.doc.transact(() => {
        m.set("r", r);
        m.set("x", Math.round(at.x));
        m.set("y", Math.round(at.y));
      });
      n.endStep();
    } else if (m) position(g.el, m);
    delete g.el.dataset.r;
  }
  if (g.kind === "bend") {
    const m = n.items.get(g.id);
    const b = parseFloat(g.el.dataset.bend ?? "");
    delete g.el.dataset.bend;
    if (m && !cancelled && !Number.isNaN(b) && b !== bendOf(m)) {
      const at = clampEl(g.el, m.get("x") as number, m.get("y") as number, rotationOf(m));
      n.doc.transact(() => {
        setStyle(m, { bend: b });
        m.set("x", Math.round(at.x));
        m.set("y", Math.round(at.y));
      });
      n.endStep();
    } else if (m) drawBend(g.id, g.el, m);
  }
  if (g.kind === "resize") {
    const m = n.items.get(g.id);
    if (m && !cancelled) {
      const at = clampEl(g.el, m.get("x") as number, m.get("y") as number, rotationOf(m));
      n.doc.transact(() => {
        m.set("w", Math.round(parseFloat(g.el.style.width)));
        if (g.image) m.set("h", Math.round(parseFloat(g.el.style.height)));
        m.set("x", Math.round(at.x));
        m.set("y", Math.round(at.y));
      });
      n.endStep();
    } else if (m) position(g.el, m);
  }
}

surface.addEventListener("pointerdown", (e) => {
  if (!note) return;
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  cancelHold();
  if (pointers.size === 2) {
    const first = gesture;
    if (first?.kind === "move") {
      // Two fingers that started on an item rotate it (the move is undone).
      const m = note.items.get(first.id);
      if (m) position(first.el, m);
      const [lo, hi] = m ? scaleRange(m, first.el) : [1, 1];
      gesture = { kind: "twist", id: first.id, el: first.el, a0: pinchState().angle, r0: rotationOf(m), pinch: startPinch(lo, hi) };
      dragging.add(first.id);
      return;
    }
    if (first?.kind === "group" && !first.moved) {
      // Two fingers on a selected group (or drawing) turn it.
      previewStrokes(first.strokes, 0, 0);
      gesture = startTurn(null);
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
  if (target.closest(".item.editing .cm-editor")) return;
  // A checklist box ticks with one click, selected or not (plan 0018).
  const task = target.closest<HTMLElement>(".text-body .md-task");
  if (task?.dataset.pos && e.button === 0 && tools.tool === "select" && !e.shiftKey) {
    const item = task.closest<HTMLElement>(".item");
    if (item?.dataset.id && !item.classList.contains("editing")) {
      e.preventDefault();
      tickTask(item.dataset.id, Number(task.dataset.pos));
      return;
    }
  }
  // A selected link's own controls (play, video controls, its URL text) work as usual.
  if (
    target.closest(".item.link.selected .link-card :is(span, button), .item.selected > .link-open, .item.selected > .media-play, .item.audio.selected :is(button, .audio-track), .item.file.selected :is(.audio-play, .audio-track)") &&
    !surface.classList.contains("multi")
  )
    return;

  surface.setPointerCapture(e.pointerId);
  if (e.button === 1 || spaceHeld) {
    e.preventDefault();
    return startPan(e);
  }
  if (e.button !== 0) return;

  if (tools.tool === "text") {
    // On a text box: type in it, as Select would. Anywhere else: place a new box.
    const id = target.closest<HTMLElement>(".item")?.dataset.id;
    if (id && note.items.get(id)?.get("kind") === "text") setTool("select");
    else {
      e.preventDefault();
      leaveFocus();
      const at = toCanvas(e.clientX, e.clientY);
      gesture = { kind: "place", start: at, end: at };
      return;
    }
  }
  if (tools.tool !== "select") {
    e.preventDefault();
    gesture = { kind: "ink" };
    inkDown(inkPoint(e));
    return;
  }

  if (target.id === "sel-rotate") {
    e.preventDefault();
    gesture = startTurn({ x: e.clientX, y: e.clientY });
    return;
  }
  const itemEl = target.closest<HTMLDivElement>(".item");
  const at = toCanvas(e.clientX, e.clientY);
  const stroke = itemEl ? null : strokeAt(at, 6 / view.s);
  const key = itemEl ? itemKey(itemEl.dataset.id!) : stroke ? strokeKey(stroke) : null;
  if (!key) {
    leaveFocus();
    if (e.pointerType === "mouse") {
      // Mouse: dragging on empty canvas draws a selection box (Shift adds to the
      // selection). Pan with the wheel, Space+drag or the middle button.
      e.preventDefault();
      const base = e.shiftKey ? new Set(selection) : new Set<string>();
      if (!e.shiftKey) setSelection([]);
      gesture = { kind: "marquee", start: at, base };
      return;
    }
    // Touch and pen: one finger pans. While selecting, only a tap ends the selection.
    if (selecting) return startPan(e, stopSelecting);
    setSelection([]);
    return startPan(e);
  }
  e.preventDefault(); // no focus or text selection while dragging
  if (e.shiftKey) {
    // Shift+click adds or removes one element.
    leaveFocus();
    if (!selection.delete(key)) selection.add(key);
    showSelection();
    return;
  }
  const touch = e.pointerType !== "mouse";
  if (selecting && touch && !selection.has(key)) return startPan(e, () => setSelection([key], true));
  if (touch && !selecting) startHold(e, key);
  // A stroke, or an item that is part of a group selection: move the whole selection.
  if (!itemEl || selecting || (selection.has(key) && selection.size > 1)) {
    leaveFocus();
    if (!selection.has(key)) setSelection([key]);
    const { items, strokes } = selectedParts();
    const parts = items.flatMap((id) => {
      const rec = els.get(id);
      return rec ? [{ id, el: rec.el, ox: rec.el.offsetLeft, oy: rec.el.offsetTop }] : [];
    });
    for (const p of parts) dragging.add(p.id);
    gesture = { kind: "group", start: at, parts, strokes, bounds: selectionBounds(), dx: 0, dy: 0, moved: false };
    if (selecting && touch) gesture.tapOut = key;
    return;
  }
  const id = itemEl.dataset.id!;
  if (editingId() !== id) {
    leaveFocus();
  }
  select(id);
  const start = toCanvas(e.clientX, e.clientY);
  dragging.add(id);
  if (target.classList.contains("bend")) {
    leaveFocus(); // show the arc while bending
    const m = note.items.get(id);
    // About one on-screen box width of travel (within limits) from straight to a full
    // circle, whatever the zoom; k is degrees per canvas unit.
    const w = itemEl.offsetWidth * view.s;
    const k = (MAX_TRAVEL_BEND / Math.max(120, Math.min(w, 300))) * view.s;
    gesture = { kind: "bend", id, el: itemEl, start, b0: bendOf(m), rad: (rotationOf(m) * Math.PI) / 180, k };
    return;
  }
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
        image: itemEl.classList.contains("image") || itemEl.classList.contains("link"),
        rad: (rotationOf(note.items.get(id)) * Math.PI) / 180,
      }
    : { kind: "move", id, el: itemEl, start, ox: itemEl.offsetLeft, oy: itemEl.offsetTop, moved: false };
});

surface.addEventListener("pointermove", (e) => {
  if (pointers.has(e.pointerId)) pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (hold && Math.hypot(e.clientX - hold.x, e.clientY - hold.y) > HOLD_SLOP) cancelHold();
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
    g.el.style.transform = transformOf(r, pinchScale(g.pinch));
    return;
  }
  if (g.kind === "turn") {
    if (g.twist && pointers.size < 2) return;
    if (g.twist) pinchScale(g.pinch);
    const a = g.twist ? pinchState().angle : Math.atan2(e.clientY - g.scr.y, e.clientX - g.scr.x);
    previewTurn(g, snapAngle(deg(a - g.a0), !g.twist && e.shiftKey ? 15 : 0));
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
    if (g.tap) {
      if (Math.hypot(e.clientX - g.sx, e.clientY - g.sy) < HOLD_SLOP) return; // still a tap
      g.tap = undefined;
    }
    view.x = g.vx + e.clientX - g.sx;
    view.y = g.vy + e.clientY - g.sy;
    return applyView();
  }
  if (g.kind === "ink") return inkMove(inkPoint(e), view.s);
  const p = toCanvas(e.clientX, e.clientY);
  if (g.kind === "place") {
    // The width being drawn; the box's height comes from its text.
    g.end = p;
    marqueeEl.hidden = false;
    marqueeEl.classList.add("place");
    marqueeEl.style.left = `${Math.min(g.start.x, p.x)}px`;
    marqueeEl.style.top = `${Math.min(g.start.y, p.y)}px`;
    marqueeEl.style.width = `${Math.abs(p.x - g.start.x)}px`;
    marqueeEl.style.height = `${Math.max(34, Math.abs(p.y - g.start.y))}px`;
    return;
  }
  if (g.kind === "marquee") {
    marqueeEl.classList.remove("place");
    const b = { x: Math.min(g.start.x, p.x), y: Math.min(g.start.y, p.y), w: Math.abs(p.x - g.start.x), h: Math.abs(p.y - g.start.y) };
    marqueeEl.hidden = false;
    marqueeEl.style.left = `${b.x}px`;
    marqueeEl.style.top = `${b.y}px`;
    marqueeEl.style.width = `${b.w}px`;
    marqueeEl.style.height = `${b.h}px`;
    setSelection([...g.base, ...itemsIn(b).map(itemKey), ...strokesIn(b).map(strokeKey)]);
    return;
  }
  if (g.kind === "group") {
    const raw = { x: p.x - g.start.x, y: p.y - g.start.y };
    if (!g.moved && Math.hypot(raw.x, raw.y) * view.s < 3) return; // still a click
    g.moved = true;
    // On the grid, the group's top-left corner lands on a grid point.
    if (g.bounds && gridOn() && !e.altKey) {
      raw.x = snap(g.bounds.x + raw.x) - g.bounds.x;
      raw.y = snap(g.bounds.y + raw.y) - g.bounds.y;
    }
    const d = keepOnPage(g.bounds, raw.x, raw.y);
    g.dx = d.x;
    g.dy = d.y;
    if (g.bounds) guides(g.bounds.x + d.x, g.bounds.y + d.y, e.altKey);
    for (const part of g.parts) {
      part.el.style.left = `${part.ox + d.x}px`;
      part.el.style.top = `${part.oy + d.y}px`;
    }
    previewStrokes(g.strokes, d.x, d.y);
    drawSelBox(g.bounds, d.x, d.y);
    return;
  }
  if (g.kind === "move") {
    const dx = p.x - g.start.x;
    const dy = p.y - g.start.y;
    if (!g.moved && Math.hypot(dx, dy) * view.s < 3) return; // still a click
    g.moved = true;
    const at = clampEl(g.el, snap(g.ox + dx, e.altKey), snap(g.oy + dy, e.altKey), rotationOf(note?.items.get(g.id)));
    g.el.style.left = `${at.x}px`;
    g.el.style.top = `${at.y}px`;
    guides(at.x, at.y, e.altKey);
  }
  if (g.kind === "bend") {
    const m = note?.items.get(g.id);
    if (!m) return;
    // Up (along the item's own, possibly rotated, axis) bends into an arch, down a bowl.
    const across = -(p.x - g.start.x) * Math.sin(g.rad) + (p.y - g.start.y) * Math.cos(g.rad);
    const b = snapBend(g.b0 - across * g.k, e.shiftKey ? 15 : 0);
    g.el.dataset.bend = String(b);
    drawBend(g.id, g.el, m, b);
    return;
  }
  if (g.kind === "resize") {
    // Measure the drag along the item's own (possibly rotated) axes.
    const dx = p.x - g.start.x;
    const dy = p.y - g.start.y;
    const along = dx * Math.cos(g.rad) + dy * Math.sin(g.rad);
    const across = -dx * Math.sin(g.rad) + dy * Math.cos(g.rad);
    // On the grid (unrotated items), the right edge lands on a grid line.
    const free = e.altKey || !!g.rad;
    const left = g.el.offsetLeft;
    let w = Math.max(MIN_W, snap(left + g.ow + along, free) - left);
    // An unrotated item stops growing at the page edge; a rotated one is moved back
    // inside when the resize ends.
    const room = page && !g.rad ? { w: page.w - g.el.offsetLeft, h: page.h - g.el.offsetTop } : null;
    if (room) w = Math.min(w, Math.max(MIN_W, room.w));
    if (g.image) {
      // Images keep their proportions unless Shift is held.
      const top = g.el.offsetTop;
      let h = e.shiftKey ? Math.max(MIN_W, snap(top + g.oh + across, free) - top) : (w * g.oh) / g.ow;
      if (room && h > room.h) {
        if (!e.shiftKey) w = Math.max(MIN_W, (room.h * g.ow) / g.oh);
        h = e.shiftKey ? Math.max(MIN_W, room.h) : (w * g.oh) / g.ow;
      }
      g.el.style.width = `${w}px`;
      g.el.style.height = `${h}px`;
      guides(left + w, e.shiftKey ? top + h : undefined, free);
    } else {
      g.el.style.width = `${w}px`;
      guides(left + w, undefined, free);
    }
  }
});

/** Where the last pointer was released (a click on a text box puts the caret there). */
let lastUp: Point | undefined;

function pointerEnd(e: PointerEvent): void {
  cancelHold();
  if (!pointers.delete(e.pointerId)) return;
  lastUp = { x: e.clientX, y: e.clientY };
  if (gesture?.kind === "pinch") {
    if (pointers.size === 0) gesture = null;
    return;
  }
  if (gesture?.kind === "twist" || (gesture?.kind === "turn" && gesture.twist)) {
    // First finger up ends the twist; the other is ignored until it lifts too.
    if (pointers.size === 1) endGesture(e.type === "pointercancel");
    return;
  }
  endGesture(e.type === "pointercancel");
}
surface.addEventListener("pointerup", pointerEnd);
surface.addEventListener("pointercancel", pointerEnd);
// Holding a finger down selects; Android's own long-press menu would cancel the touch.
surface.addEventListener("contextmenu", (e) => {
  if ((hold || selecting) && !isTyping()) e.preventDefault();
});

surface.addEventListener("dblclick", (e) => {
  if (tools.tool !== "select") return;
  // The canvas captures the pointer on press, so the event's target may be the canvas
  // itself: find the item under the pointer instead.
  const item = document.elementsFromPoint(e.clientX, e.clientY).find((el) => el.closest(".item"))?.closest<HTMLElement>(".item");
  // On a video (or any player): play / pause. A single click only selects and moves it.
  if (item) {
    const body = item.querySelector<HTMLElement>(".link-body");
    if (body) togglePlay(body);
    return;
  }
  createText(toCanvas(e.clientX, e.clientY));
});

/** K: play / pause the one selected video (YouTube's key; Space pans). */
function playSelected(): boolean {
  const { items, strokes } = selectedParts();
  if (items.length !== 1 || strokes.size) return false;
  const body = els.get(items[0])?.el.querySelector<HTMLElement>(".link-body");
  return !!body && togglePlay(body) !== null;
}

// Files and links dropped anywhere in the window (Tauri's own drop handler is off:
// dragDropEnabled=false) land on the canvas: under the pointer, or in the middle of the view
// when dropped beside it. Every such drop is taken: an unhandled one makes the webview open
// the file in place of the app.
const carriesFile = (e: DragEvent): boolean => !!e.dataTransfer?.types.some((t) => t === "Files" || t === "text/uri-list");
// dragenter too: when a drag crosses into another element, WebKit asks only that. Letting go
// before the next movement would otherwise count as refused.
for (const type of ["dragenter", "dragover"] as const) {
  window.addEventListener(type, (e) => {
    if (!carriesFile(e)) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = "copy";
  });
}
window.addEventListener("drop", (e) => {
  if (!carriesFile(e)) return;
  e.preventDefault();
  const at = surface.contains(e.target as Node) ? toCanvas(e.clientX, e.clientY) : undefined;
  const files = [...e.dataTransfer!.files];
  if (files.length) return void addMedia(files, at);
  // A link dragged from a browser (plan 0016).
  const url = e.dataTransfer!.getData("text/uri-list").split(/\r?\n/).find((l) => l && !l.startsWith("#"));
  if (url && addLink(url, at)) return;
  // WebKitGTK announces a file from the file manager but withholds it.
  void nativeMedia("drop").then((found) => {
    if (found.length) return addMedia(found, at);
    toast("That couldn't be read here; add it with the Media button");
  });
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

const ARROWS: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

export function canvasKey(e: KeyboardEvent): boolean {
  if (e.key === " " && !isTyping()) {
    e.preventDefault(); // or a focused toolbar button would be "clicked" again
    spaceHeld = e.type === "keydown";
    surface.classList.toggle("panning", spaceHeld);
    return true;
  }
  const arrow = ARROWS[e.key];
  if (arrow && !isTyping() && selection.size && note) {
    // Arrows nudge the selection (Shift: 10 units). Releasing the key ends the undo
    // step, so holding an arrow down is one step.
    e.preventDefault();
    if (e.type === "keyup") note.endStep();
    else if (gridOn() && !e.altKey) {
      // On the grid, arrows step the selection's corner to the next grid line.
      const b = selectionBounds();
      if (b) nudge(arrow[0] && nextLine(b.x, arrow[0]) - b.x, arrow[1] && nextLine(b.y, arrow[1]) - b.y);
    } else nudge(arrow[0] * (e.shiftKey ? 10 : 1), arrow[1] * (e.shiftKey ? 10 : 1));
    return true;
  }
  if (e.type !== "keydown") return false;
  if (e.key === "Escape") {
    // Always back to plain Select: stop typing, drop the selection, leave Draw/Erase/Text.
    leaveFocus();
    setSelection([]);
    setTool("select");
    return true;
  }
  if ((e.key === "k" || e.key === "K") && !isTyping() && !e.ctrlKey && !e.metaKey && !e.altKey && playSelected()) return true;
  if ((e.key === "Delete" || e.key === "Backspace") && !isTyping() && selection.size && note) {
    deleteSelected();
    return true;
  }
  return false;
}
