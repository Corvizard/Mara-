// Backdrops (plan 0022): up to four pictures, each laid over the window and seen through
// the parts the user ticks for it (sidebar, top bar, canvas, toolbar; one picture per part).
// Each part draws its picture in its own ::before layer, shifted by the part's place in the
// window, so parts sharing a picture look like windows into one image. (Not
// `background-attachment: fixed`: Android WebViews don't do it reliably.)
import { $ } from "./dom";

export type Part = "sidebar" | "header" | "canvas" | "tools";
export type Fit = "cover" | "contain" | "tile";

export interface Backdrop {
  /** The picture's id in this device's picture store (pictures.ts). */
  picture: string;
  /** What CSS draws: an object URL of the stored picture, "" until it has loaded. */
  image: string;
  parts: Part[];
  fit: Fit;
  opacity: number;
  /** The picture's centre, offset from the window's centre, in window widths/heights. */
  x: number;
  y: number;
  scale: number;
}

export const PARTS: [Part, string][] = [
  ["sidebar", "Sidebar"],
  ["header", "Top bar"],
  ["canvas", "Canvas"],
  ["tools", "Toolbar"],
];
export const FITS: [Fit, string][] = [
  ["cover", "Fill"],
  ["contain", "Fit"],
  ["tile", "Tile"],
];

const element = (p: Part): HTMLElement =>
  p === "header" ? document.querySelector("#main > header")! : $(p === "canvas" ? "surface" : p);

const VARS = ["img", "w", "h", "x", "y", "repeat", "opacity"];
let shown: Backdrop[] = [];
/** The picture being adjusted by hand: drawn over the whole window. */
let adjusting: Backdrop | null = null;
const natural = new Map<string, { w: number; h: number }>();
const observer = new ResizeObserver(() => place());
addEventListener("resize", () => place());

/** Draw picture `b` in `el`'s layer: its rectangle in the window, shifted by `el`'s place. */
function paint(el: HTMLElement, b: Backdrop): void {
  const size = natural.get(b.image);
  const st = el.style;
  st.setProperty("--bd-img", `url("${b.image}")`);
  st.setProperty("--bd-repeat", b.fit === "tile" ? "repeat" : "no-repeat");
  st.setProperty("--bd-opacity", String(b.opacity));
  if (!size) return;
  const [W, H] = [innerWidth, innerHeight];
  const fit = b.fit === "cover" ? Math.max(W / size.w, H / size.h) : b.fit === "contain" ? Math.min(W / size.w, H / size.h) : 1;
  const [w, h] = [size.w * fit * b.scale, size.h * fit * b.scale];
  const r = el.getBoundingClientRect();
  st.setProperty("--bd-w", `${w}px`);
  st.setProperty("--bd-h", `${h}px`);
  st.setProperty("--bd-x", `${W / 2 + b.x * W - w / 2 - r.left}px`);
  st.setProperty("--bd-y", `${H / 2 + b.y * H - h / 2 - r.top}px`);
}

/** The picture shown on the canvas and its natural size, once decoded (for export). */
export function canvasPicture(): { b: Backdrop; w: number; h: number } | null {
  const b = shown.find((s) => s.parts.includes("canvas"));
  const size = b && natural.get(b.image);
  return b && size ? { b, ...size } : null;
}

/** Size and place every shown picture for the current window. */
function place(): void {
  for (const [p] of PARTS) {
    const b = shown.find((s) => s.parts.includes(p));
    if (b) paint(element(p), b);
  }
  if (adjusting) paint($("backdrop-adjust"), adjusting);
}

/** Show the pictures, each on its parts (a part shows at most one: the first that names it).
 *  Cheap when only opacity, parts or placement changed. */
export function applyBackdrops(all: Backdrop[]): void {
  const list = all.filter((b) => b.image);
  shown = list;
  for (const [p] of PARTS) {
    const el = element(p);
    const on = list.some((b) => b.parts.includes(p));
    el.toggleAttribute("data-backdrop", on);
    if (on) observer.observe(el);
    else {
      observer.unobserve(el);
      for (const v of VARS) el.style.removeProperty(`--bd-${v}`);
    }
  }
  for (const b of list) {
    if (natural.has(b.image)) continue;
    const img = new Image();
    img.src = b.image;
    void img.decode().then(
      () => {
        natural.set(b.image, { w: img.naturalWidth, h: img.naturalHeight });
        place();
      },
      () => {},
    );
  }
  place();
}

/** Move and resize the picture by hand over the whole window; `done` when finished. */
export function adjustBackdrop(b: Backdrop, done: () => void): void {
  const overlay = $("backdrop-adjust");
  const pointers = new Map<number, { x: number; y: number }>();
  const clampScale = (s: number): number => Math.min(10, Math.max(0.1, s));
  overlay.hidden = false;
  adjusting = b;
  place();

  const down = (e: PointerEvent): void => {
    if ((e.target as Element).closest("button")) return;
    overlay.setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  };
  const move = (e: PointerEvent): void => {
    const last = pointers.get(e.pointerId);
    if (!last) return;
    const now = { x: e.clientX, y: e.clientY };
    if (pointers.size === 1) {
      b.x += (now.x - last.x) / innerWidth;
      b.y += (now.y - last.y) / innerHeight;
    } else {
      // Two fingers: scale by how their distance changed (this finger moved).
      const other = [...pointers].find(([id]) => id !== e.pointerId)![1];
      const before = Math.hypot(last.x - other.x, last.y - other.y);
      const after = Math.hypot(now.x - other.x, now.y - other.y);
      if (before > 0) b.scale = clampScale(b.scale * (after / before));
    }
    pointers.set(e.pointerId, now);
    place();
  };
  const up = (e: PointerEvent): void => {
    pointers.delete(e.pointerId);
  };
  const wheel = (e: WheelEvent): void => {
    e.preventDefault();
    b.scale = clampScale(b.scale * Math.exp(-e.deltaY * 0.0015));
    place();
  };
  const reset = (): void => {
    b.x = 0;
    b.y = 0;
    b.scale = 1;
    place();
  };
  const key = (e: KeyboardEvent): void => {
    e.stopPropagation(); // no canvas shortcuts while adjusting
    if (e.key === "Escape" || e.key === "Enter") {
      e.preventDefault();
      finish();
    }
  };
  const resetButton = $("backdrop-reset");
  const doneButton = $("backdrop-done");
  const finish = (): void => {
    overlay.hidden = true;
    adjusting = null;
    overlay.removeEventListener("pointerdown", down);
    overlay.removeEventListener("pointermove", move);
    overlay.removeEventListener("pointerup", up);
    overlay.removeEventListener("pointercancel", up);
    overlay.removeEventListener("wheel", wheel);
    resetButton.removeEventListener("click", reset);
    doneButton.removeEventListener("click", finish);
    document.removeEventListener("keydown", key, true);
    done();
  };
  overlay.addEventListener("pointerdown", down);
  overlay.addEventListener("pointermove", move);
  overlay.addEventListener("pointerup", up);
  overlay.addEventListener("pointercancel", up);
  overlay.addEventListener("wheel", wheel, { passive: false });
  resetButton.addEventListener("click", reset);
  doneButton.addEventListener("click", finish);
  document.addEventListener("keydown", key, true);
}
