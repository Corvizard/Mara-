// Backdrop (plan 0022): one picture laid over the window, seen through the parts the user
// ticks (sidebar, top bar, canvas, toolbar). Each ticked part draws it in its own ::before
// layer, shifted by the part's place in the window, so the parts look like windows into one
// picture. (Not `background-attachment: fixed`: Android WebViews don't do it reliably.)
import { $ } from "./dom";

export type Part = "sidebar" | "header" | "canvas" | "tools";
export type Fit = "cover" | "contain" | "tile";

export interface Backdrop {
  /** A data URL made by `imageFrom` (theme.ts). */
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

let shown: Backdrop | null = null;
let natural = { w: 0, h: 0 };
let loaded = "";
const observer = new ResizeObserver(() => place());
addEventListener("resize", () => place());

/** Size and place the picture for the current window, and each part's offset. */
function place(): void {
  if (!shown || !natural.w) return;
  const root = document.documentElement.style;
  const [W, H] = [innerWidth, innerHeight];
  const fit = shown.fit === "cover" ? Math.max(W / natural.w, H / natural.h) : shown.fit === "contain" ? Math.min(W / natural.w, H / natural.h) : 1;
  const k = fit * shown.scale;
  const [w, h] = [natural.w * k, natural.h * k];
  root.setProperty("--bd-w", `${w}px`);
  root.setProperty("--bd-h", `${h}px`);
  root.setProperty("--bd-x", `${W / 2 + shown.x * W - w / 2}px`);
  root.setProperty("--bd-y", `${H / 2 + shown.y * H - h / 2}px`);
  for (const [p] of PARTS) {
    const el = element(p);
    if (!el.hasAttribute("data-backdrop")) continue;
    const r = el.getBoundingClientRect();
    el.style.setProperty("--left", `${r.left}px`);
    el.style.setProperty("--top", `${r.top}px`);
  }
}

/** Show `b` (or no backdrop). Cheap when only opacity, parts or placement changed. */
export function applyBackdrop(b: Backdrop | null): void {
  shown = b;
  const root = document.documentElement.style;
  for (const [p] of PARTS) {
    const el = element(p);
    const on = !!b?.parts.includes(p);
    el.toggleAttribute("data-backdrop", on);
    if (on) observer.observe(el);
    else observer.unobserve(el);
  }
  if (!b) {
    for (const v of ["img", "w", "h", "x", "y", "repeat", "opacity"]) root.removeProperty(`--bd-${v}`);
    loaded = "";
    return;
  }
  root.setProperty("--bd-repeat", b.fit === "tile" ? "repeat" : "no-repeat");
  root.setProperty("--bd-opacity", String(b.opacity));
  if (loaded === b.image) return place();
  loaded = b.image;
  root.setProperty("--bd-img", `url("${b.image}")`);
  const img = new Image();
  img.src = b.image;
  void img.decode().then(
    () => {
      if (loaded !== b.image) return;
      natural = { w: img.naturalWidth, h: img.naturalHeight };
      place();
    },
    () => {},
  );
}

/** Move and resize the picture by hand over the whole window; `done` when finished. */
export function adjustBackdrop(b: Backdrop, done: () => void): void {
  const overlay = $("backdrop-adjust");
  const pointers = new Map<number, { x: number; y: number }>();
  const clampScale = (s: number): number => Math.min(10, Math.max(0.1, s));
  overlay.hidden = false;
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
