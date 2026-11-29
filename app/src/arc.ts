// Text on an arc (plan 0014). A text box with a `bend` (degrees of arc, −360…360; negative
// bends the other way) shows each line on its own concentric circular arc, in an SVG
// next to its textarea. The text's own length sets the arc: at 360° the longest line goes
// all the way round. The textarea stays for editing: a bent box is straight while you type.
import { DEFAULT_SIZE, fontFamily, type TextStyle } from "./textstyle";

const NS = "http://www.w3.org/2000/svg";
/** Same as `.item textarea` line-height. */
const LINE = 1.4;
/** Glyph extents above and below the baseline, in font sizes (generous, font-agnostic). */
const ASC = 0.95;
const DESC = 0.3;
/** Gap left where a full circle's text meets itself, in font sizes. */
const GAP = 0.6;

export const MAX_BEND = 360;

/** Snap a bend to straight, a half circle or a full circle when close; Shift: 15° steps. */
export function snapBend(b: number, step = 0): number {
  let v = Math.max(-MAX_BEND, Math.min(MAX_BEND, b));
  if (step) v = Math.round(v / step) * step;
  for (const k of [0, 180, -180, 360, -360]) if (Math.abs(v - k) < 6) v = k;
  return Math.round(v);
}

let measurer: CanvasRenderingContext2D | null = null;

/** Width of the longest line in this style (canvas text metrics: no layout pass). */
function longest(lines: string[], s: TextStyle, size: number): number {
  measurer ??= document.createElement("canvas").getContext("2d");
  if (!measurer) return Math.max(...lines.map((l) => l.length)) * size * 0.55;
  measurer.font = `${s.i ? "italic " : ""}${s.b ? "700 " : ""}${size}px ${fontFamily(s.font)}`;
  return Math.max(...lines.map((l) => measurer!.measureText(l).width));
}

/** Draw `text` on `svg`, bent `bend` degrees, lines centred on the arc. Sets the SVG's
 *  size and returns it. */
export function drawArc(svg: SVGSVGElement, idPrefix: string, text: string, s: TextStyle, bend: number): { w: number; h: number } {
  const size = s.size ?? DEFAULT_SIZE;
  const lh = size * LINE;
  const asc = size * ASC;
  const desc = size * DESC;
  const t = (Math.abs(bend) * Math.PI) / 180;
  const half = t / 2;
  const lines = text.split("\n");
  const up = bend > 0; // an arch (centre below) rather than a bowl (centre above)
  // The text's length spans the arc. A bowl's letters point at the centre, so measure
  // there at their middle height, or their tops crowd together on a small circle.
  const R = Math.max(lh / 2, (longest(lines, s, size) + GAP * size) / t + (up ? 0 : asc / 2));
  // An arch stacks later lines inside it (smaller circles), a bowl outside it.
  const radii = lines.map((_, k) => Math.max(lh / 2, up ? R - k * lh : R + k * lh));
  const rLast = radii[radii.length - 1];
  const rOuter = up ? R + asc : rLast + desc;
  const halfW = (half >= Math.PI / 2 ? rOuter : rOuter * Math.sin(half)) + size * 0.3;
  const w = Math.ceil(2 * halfW);
  const cx = w / 2;
  const c = Math.cos(half); // the arc's ends are its lowest (arch) / highest (bowl) points
  let cy: number;
  let h: number;
  if (up) {
    cy = R + asc;
    h = Math.max(cy - (rLast - desc) * c, cy - (R + asc) * c, cy - rLast + desc);
  } else {
    cy = -Math.min((R - asc) * c, (rLast + desc) * c);
    h = cy + rLast + desc;
  }
  h = Math.ceil(h + 1);

  const at = (r: number, phi: number): string =>
    `${(cx + r * Math.sin(phi)).toFixed(2)} ${(cy + (up ? -1 : 1) * r * Math.cos(phi)).toFixed(2)}`;
  const sweep = up ? 1 : 0;
  svg.replaceChildren();
  svg.setAttribute("width", String(w));
  svg.setAttribute("height", String(h));
  svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
  svg.style.color = s.color && s.color !== "fg" ? s.color : "";
  lines.forEach((line, k) => {
    const r = radii[k];
    const id = `${idPrefix}-${k}`;
    const path = document.createElementNS(NS, "path");
    path.id = id;
    // Two halves, so a full circle (start = end) is still a valid path.
    const arc = `A ${r.toFixed(2)} ${r.toFixed(2)} 0 0 ${sweep}`;
    path.setAttribute("d", `M ${at(r, -half)} ${arc} ${at(r, 0)} ${arc} ${at(r, half)}`);
    path.setAttribute("fill", "none");
    const el = document.createElementNS(NS, "text");
    const st = el.style;
    st.fontFamily = fontFamily(s.font);
    st.fontSize = `${size}px`;
    st.fontWeight = s.b ? "700" : "";
    st.fontStyle = s.i ? "italic" : "";
    st.textDecoration = s.u ? "underline" : "";
    el.setAttribute("fill", "currentColor");
    el.setAttribute("text-anchor", "middle");
    const tp = document.createElementNS(NS, "textPath");
    tp.setAttribute("href", `#${id}`);
    tp.setAttribute("startOffset", "50%");
    tp.setAttribute("text-anchor", "middle");
    tp.textContent = line;
    el.append(tp);
    svg.append(path, el);
  });
  return { w, h };
}
