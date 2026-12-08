// Custom colour popover (plan 0015): pops out of the colour-wheel swatch, inside Mara's own
// interface (no system colour window). A saturation/brightness square, a hue slider and a
// hex field; "Use" or Enter applies the colour like a swatch.
import { $, dismissable } from "./dom";

type Hsv = { h: number; s: number; v: number };

const panel = $("color-panel");
const button = $<HTMLButtonElement>("custom-color");
const sv = $("cp-sv");
const dot = $("cp-dot");
const hue = $<HTMLInputElement>("cp-hue");
const hex = $<HTMLInputElement>("cp-hex");
const preview = $("cp-preview");

let cur: Hsv = { h: 30, s: 1, v: 1 };
let onPick: (c: string) => void = () => {};
/** What the popover is opened from, and who gets the colour: the toolbar swatch, or a
 *  caller of `openColorPanel` (Appearance, plan 0022). */
let anchor: HTMLElement = button;
let once: ((c: string) => void) | null = null;

function toHex({ h, s, v }: Hsv): string {
  const f = (n: number): string => {
    const k = (n + h / 60) % 6;
    const c = v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
    return Math.round(c * 255)
      .toString(16)
      .padStart(2, "0");
  };
  return `#${f(5)}${f(3)}${f(1)}`;
}

function fromHex(c: string): Hsv | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(c.trim());
  if (!m) return null;
  const n = parseInt(m[1], 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((x) => x / 255);
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  let h = 0;
  if (d) h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return { h: (h * 60 + 360) % 360, s: max ? d / max : 0, v: max };
}

/** Show `cur` everywhere except the control being used (`from`). */
function show(from?: "hex"): void {
  const c = toHex(cur);
  sv.style.background = `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, hsl(${cur.h} 100% 50%))`;
  dot.style.left = `${cur.s * 100}%`;
  dot.style.top = `${(1 - cur.v) * 100}%`;
  hue.value = String(Math.round(cur.h));
  preview.style.background = c;
  if (from !== "hex") hex.value = c;
}

function place(): void {
  const b = anchor.getBoundingClientRect();
  const w = panel.offsetWidth;
  panel.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, b.left + b.width / 2 - w / 2))}px`;
  // Above the anchor (the toolbar is at the bottom), or below it when there's no room.
  if (b.top > panel.offsetHeight + 20) {
    panel.style.top = "";
    panel.style.bottom = `${innerHeight - b.top + 10}px`;
  } else {
    panel.style.bottom = "";
    panel.style.top = `${b.bottom + 10}px`;
  }
}

function open(): void {
  panel.hidden = false;
  show();
  place();
}

export function closeColorPanel(): void {
  panel.hidden = true;
}

function use(): void {
  const c = fromHex(hex.value);
  if (c) cur = c;
  closeColorPanel();
  (once ?? onPick)(toHex(cur));
}

/** Open the popover at `at`, starting from `color`; `pick` gets the chosen `#rrggbb`. */
export function openColorPanel(at: HTMLElement, color: string, pick: (c: string) => void): void {
  anchor = at;
  once = pick;
  const c = fromHex(color);
  if (c) cur = c;
  open();
}

/** `pick` receives the chosen colour as `#rrggbb`. */
export function initColorPanel(pick: (c: string) => void): void {
  onPick = pick;
  button.addEventListener("click", () => {
    if (!panel.hidden) return closeColorPanel();
    anchor = button;
    once = null;
    open();
  });
  // Presses inside keep the focus where it is (a text box being typed in), except the
  // hex field, which needs it.
  panel.addEventListener("pointerdown", (e) => {
    if (e.target !== hex) e.preventDefault();
  });
  const fromPointer = (e: PointerEvent): void => {
    const r = sv.getBoundingClientRect();
    cur.s = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    cur.v = 1 - Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
    show();
  };
  sv.addEventListener("pointerdown", (e) => {
    sv.setPointerCapture(e.pointerId);
    fromPointer(e);
  });
  sv.addEventListener("pointermove", (e) => {
    if (sv.hasPointerCapture(e.pointerId)) fromPointer(e);
  });
  // The panel cancels presses (above), which also cancels a range input's own drag: the
  // slider follows the pointer itself, like the square. The keyboard still uses "input".
  const hueFromPointer = (e: PointerEvent): void => {
    const r = hue.getBoundingClientRect();
    const thumb = 14; // #cp-hue::-webkit-slider-thumb width
    const f = (e.clientX - r.left - thumb / 2) / (r.width - thumb);
    hue.value = String(Math.round(Math.min(1, Math.max(0, f)) * Number(hue.max || 360)));
    hue.dispatchEvent(new Event("input"));
  };
  // Followed on the window until release, so leaving the slider keeps dragging; no
  // pointer capture, which WebKitGTK refuses for some pointers.
  let hueDrag: number | null = null;
  hue.addEventListener("pointerdown", (e) => {
    hueDrag = e.pointerId;
    hueFromPointer(e);
  });
  addEventListener("pointermove", (e) => {
    if (e.pointerId === hueDrag) hueFromPointer(e);
  });
  const hueEnd = (e: PointerEvent): void => {
    if (e.pointerId === hueDrag) hueDrag = null;
  };
  addEventListener("pointerup", hueEnd);
  addEventListener("pointercancel", hueEnd);
  hue.addEventListener("input", () => {
    cur.h = Number(hue.value);
    // A grey, white or black colour has no hue to show: moving the slider would change
    // nothing but the square. Lift it to a visible colour, which the square then refines.
    if (cur.s < 0.1) cur.s = 0.6;
    if (cur.v < 0.15) cur.v = 0.8;
    show();
  });
  hex.addEventListener("input", () => {
    const c = fromHex(hex.value);
    if (c) {
      cur = c;
      show("hex");
    }
  });
  hex.addEventListener("keydown", (e) => {
    e.stopPropagation(); // typing here isn't a canvas shortcut
    if (e.key === "Enter") {
      e.preventDefault();
      use();
    }
    if (e.key === "Escape") closeColorPanel();
  });
  $("cp-use").addEventListener("click", use);
  dismissable(panel, "#color-panel, #custom-color", closeColorPanel);
  addEventListener("resize", () => {
    if (!panel.hidden) place();
  });
}
