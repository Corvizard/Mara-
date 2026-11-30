// Whole-box text styles (plan 0012). A style is a set of optional keys on the item's
// Y.Map; a missing key means the default, so notes from before styles look unchanged.
import type { Item } from "./doc";

export interface TextStyle {
  /** A bundled font ID (`sans`, `serif`, `mono`, `hand`) or `sys:<family name>`. */
  font?: string;
  /** Font size in canvas units. */
  size?: number;
  /** `fg` (follows the theme) or a hex colour. */
  color?: string;
  align?: "left" | "center" | "right";
  b?: boolean;
  i?: boolean;
  u?: boolean;
  /** Degrees of arc the text follows, −360…360 (plan 0014, `arc.ts`); 0 is straight. */
  bend?: number;
}

export const STYLE_KEYS = ["font", "size", "color", "align", "b", "i", "u", "bend"] as const;
export type StyleKey = (typeof STYLE_KEYS)[number];

export const DEFAULT_SIZE = 16;
export const MIN_SIZE = 8;
export const MAX_SIZE = 200;
export const SIZE_PRESETS: [string, number][] = [
  ["Small", 13],
  ["Normal", 16],
  ["Large", 24],
  ["Title", 36],
];

/** Bundled fonts: ID → label and CSS family (the @font-face names in styles.css). */
export const BUNDLED: Record<string, { label: string; family: string }> = {
  sans: { label: "Inter", family: '"Mara Inter", system-ui, sans-serif' },
  serif: { label: "Literata", family: '"Mara Literata", Georgia, serif' },
  mono: { label: "JetBrains Mono", family: '"Mara JetBrains Mono", ui-monospace, monospace' },
  hand: { label: "Caveat", family: '"Mara Caveat", cursive' },
};

/** The style stored on an item (only the keys it has). */
export function styleOf(m: Item): TextStyle {
  const s: Record<string, unknown> = {};
  for (const k of STYLE_KEYS) {
    const v = m.get(k);
    if (v !== undefined) s[k] = v;
  }
  return s as TextStyle;
}

/** Write a style change onto an item: a default value removes its key. */
export function setStyle(m: Item, change: TextStyle): void {
  for (const k of STYLE_KEYS) {
    if (!(k in change)) continue;
    const v = change[k];
    const isDefault =
      v === undefined || v === false || (k === "font" && v === "sans") || (k === "size" && v === DEFAULT_SIZE) ||
      (k === "color" && v === "fg") || (k === "align" && v === "left") || (k === "bend" && v === 0);
    if (isDefault) {
      if (m.has(k)) m.delete(k);
    } else if (m.get(k) !== v) {
      m.set(k, v);
    }
  }
}

/** CSS family for a font ID. A `sys:` font missing on this device falls back through
 *  the default, so the text still shows and the stored choice survives. */
export function fontFamily(font: string | undefined): string {
  if (font?.startsWith("sys:")) return `"${font.slice(4).replace(/["\\]/g, "")}", ${BUNDLED.sans.family}`;
  return (BUNDLED[font ?? "sans"] ?? BUNDLED.sans).family;
}

/** Show `s` on a text box (its base look; Markdown styles go on top). */
export function applyStyle(el: HTMLElement, s: TextStyle): void {
  const st = el.style;
  const size = s.size ?? DEFAULT_SIZE;
  st.fontFamily = fontFamily(s.font);
  st.fontSize = `${size}px`;
  st.fontWeight = s.b ? "700" : "";
  st.fontStyle = s.i ? "italic" : "";
  st.textDecoration = s.u ? "underline" : "";
  st.color = s.color && s.color !== "fg" ? s.color : "";
  st.textAlign = s.align ?? "";
}
