// Markdown inside a text box (plan 0018, ADR 0019): live preview. One function turns a
// box's text into line classes and marked ranges; the editor (editor.ts) and the static
// view of every other box both use it. Markup that only marks formatting (`md-hide`:
// `**`, `#`, `>`, a link's URL...) is hidden, except on the line being typed on
// (user, 2026-11-30); list bullets, checkboxes and table pipes stay visible.
import type { Tree } from "@lezer/common";
import { GFM, parser as commonmark } from "@lezer/markdown";
import { BUNDLED, fontFamily } from "./textstyle";

/** CommonMark + GitHub's tables, strikethrough, task lists and autolinks. The editor
 *  styles with this same parser, so both views always agree. */
const parser = commonmark.configure(GFM);

/** Inline nodes → a class on their text. `md-hide`: markup hidden in the preview;
 *  `md-mark`: markup that stays, dimmed. */
const MARK: Record<string, string> = {
  Emphasis: "md-em",
  StrongEmphasis: "md-strong",
  Strikethrough: "md-strike",
  InlineCode: "md-code",
  Link: "md-link",
  Autolink: "md-link",
  URL: "md-url",
  HeaderMark: "md-hide",
  EmphasisMark: "md-hide",
  StrikethroughMark: "md-hide",
  CodeMark: "md-hide",
  CodeInfo: "md-hide",
  LinkMark: "md-hide",
  LinkTitle: "md-hide",
  QuoteMark: "md-hide",
  HTMLTag: "md-hide",
  TableDelimiter: "md-mark",
  ListMark: "md-listmark",
  TaskMarker: "md-task",
};

/** Hidden markers that take the space after them along (`# `, `> `). */
const WITH_SPACE = new Set(["HeaderMark", "QuoteMark"]);

/** Block nodes → a class on every line they span. */
const LINE: Record<string, string> = {
  ATXHeading1: "md-h1",
  ATXHeading2: "md-h2",
  ATXHeading3: "md-h3",
  ATXHeading4: "md-h4",
  ATXHeading5: "md-h5",
  ATXHeading6: "md-h6",
  SetextHeading1: "md-h1",
  SetextHeading2: "md-h2",
  Blockquote: "md-quote",
  FencedCode: "md-pre",
  CodeBlock: "md-pre",
  Table: "md-table",
  HorizontalRule: "md-hr",
};

const CODE = new Set(["InlineCode", "FencedCode", "CodeBlock"]);

export interface Mark {
  from: number;
  to: number;
  cls: string;
  /** Colour, font or size of styled words (plan 0030). */
  style?: WordStyle;
  /** A styled span's tags: hidden on the caret's line too while words are highlighted
   *  (user, 2026-12-15: long; see editor.ts `decorations`). */
  always?: boolean;
}

export interface Styling {
  /** Classes for each line (index = line number). */
  lines: string[][];
  /** Classed ranges; they may overlap or nest. */
  marks: Mark[];
}

export function parseMarkdown(text: string): Tree {
  return parser.parse(text);
}

export function styleMarkdown(text: string, tree: Tree = parseMarkdown(text)): Styling {
  const starts = [0];
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) starts.push(i + 1);
  const lineAt = (pos: number): number => {
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= pos) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  };
  const lines: string[][] = starts.map(() => []);
  const marks: Mark[] = [];
  tree.iterate({
    enter: (n) => {
      const l = LINE[n.name];
      if (l) for (let k = lineAt(n.from); k <= lineAt(Math.max(n.from, n.to - 1)); k++) lines[k].push(l);
      let m = MARK[n.name];
      // A link's own URL is markup ([text](url)); a bare URL is the content.
      if (n.name === "URL" && n.node.parent?.name === "Link") m = "md-hide";
      if (!m || n.to <= n.from) return;
      const to = WITH_SPACE.has(n.name) && text[n.to] === " " ? n.to + 1 : n.to;
      marks.push({ from: n.from, to, cls: m });
    },
  });
  // Markdown has no underline; <u>…</u> is the common convention (user, 2026-11-29).
  for (const u of text.matchAll(/<u>([^\n]*?)<\/u>/g)) {
    const at = u.index ?? 0;
    if (!inCode(tree, at)) marks.push({ from: at, to: at + u[0].length, cls: "md-u" });
  }
  const tags = new Set<string>();
  for (const r of runs(text, tree)) {
    marks.push({ from: r.open, to: r.close, cls: "md-span", style: r.style });
    tags.add(`${r.from}:${r.open}`).add(`${r.close}:${r.to}`);
  }
  for (const m of marks) if (m.cls === "md-hide" && tags.has(`${m.from}:${m.to}`)) m.always = true;
  return { lines, marks };
}

function inCode(tree: Tree, pos: number): boolean {
  for (let n: ReturnType<Tree["resolveInner"]> | null = tree.resolveInner(pos, 1); n; n = n.parent) {
    if (CODE.has(n.name)) return true;
  }
  return false;
}

/** Show `text` in `el` as styled Markdown, markers kept: one `div.md-line` per line. */
export function renderMarkdown(el: HTMLElement, text: string): void {
  const { lines, marks } = styleMarkdown(text);
  const frag = document.createDocumentFragment();
  let pos = 0;
  text.split("\n").forEach((line, k) => {
    const div = document.createElement("div");
    div.className = ["md-line", ...lines[k]].join(" ");
    const start = pos;
    const end = pos + line.length;
    const cuts = new Set([start, end]);
    const here = marks.filter((m) => m.to > start && m.from < end);
    for (const m of here) {
      cuts.add(Math.max(m.from, start));
      cuts.add(Math.min(m.to, end));
    }
    const pts = [...cuts].sort((a, b) => a - b);
    for (let i = 0; i + 1 < pts.length; i++) {
      const [a, b] = [pts[i], pts[i + 1]];
      const cls = here.filter((m) => m.from <= a && m.to >= b).map((m) => m.cls);
      const piece = text.slice(a, b);
      if (!cls.length) {
        div.append(piece);
        continue;
      }
      const span = document.createElement("span");
      span.className = cls.join(" ");
      if (cls.includes("md-task")) span.dataset.pos = String(a);
      const styled = here.filter((m) => m.style && m.from <= a && m.to >= b);
      if (styled.length) span.style.cssText = wordCss(Object.assign({}, ...styled.map((m) => m.style)));
      span.textContent = piece;
      div.append(span);
    }
    if (!line.length) div.append(document.createElement("br"));
    frag.append(div);
    pos = end + 1;
  });
  el.replaceChildren(frag);
}

/** The text without its Markdown markers (for text bent on an arc). */
export function plainMarkdown(text: string): string {
  const cut = styleMarkdown(text)
    .marks.filter((m) => m.cls === "md-hide")
    .sort((a, b) => a.from - b.from);
  let out = "";
  let pos = 0;
  for (const m of cut) {
    if (m.from > pos) out += text.slice(pos, m.from);
    pos = Math.max(pos, m.to);
  }
  return out + text.slice(pos);
}

/** The new text after ticking or unticking the task box whose `[` is at `pos`. */
export function toggleTask(text: string, pos: number): string | null {
  const box = text.slice(pos, pos + 3);
  if (box === "[ ]") return `${text.slice(0, pos)}[x]${text.slice(pos + 3)}`;
  if (box === "[x]" || box === "[X]") return `${text.slice(0, pos)}[ ]${text.slice(pos + 3)}`;
  return null;
}

/* ---------------------------------------------- styled words (plan 0030) --- */
// Colour, font and size on some words: `<span style="color:#e5484d;font-family:'Caveat';
// font-size:1.5em">words</span>`, plain HTML that other Markdown apps show too. Only these
// three declarations, with checked values, on one line; any other span keeps its words
// unstyled (its tags are hidden like every HTML tag). CSS is built from the checked values,
// never from the text itself.

/** The style of some words. */
export interface WordStyle {
  /** `#rrggbb`. */
  color?: string;
  /** A font ID, as on a box: `hand`, `sys:<name>`... */
  font?: string;
  /** Times the box's size, so resizing the box keeps the proportions. */
  size?: number;
}

/** A change to the highlighted words: a value sets it, null takes it away. */
export type WordChange = { [K in keyof WordStyle]?: WordStyle[K] | null };

/** A styled run: the whole `<span …>…</span>` and where its words start and end. */
interface Run {
  from: number;
  open: number;
  close: number;
  to: number;
  style: WordStyle;
}

const SPAN = /<span style="([^"\n]*)">([^\n]*?)<\/span>/g;
const HEX = /^#[0-9a-f]{6}$/;
/** A font name that can't break out of the attribute or the CSS. */
const FONT_NAME = /^[^'";<>\\\n]{1,64}$/;
export const MIN_EM = 0.1;
export const MAX_EM = 20;

const fontName = (id: string): string => BUNDLED[id]?.label ?? id.replace(/^sys:/, "");
const fontId = (name: string): string => Object.keys(BUNDLED).find((id) => BUNDLED[id].label === name) ?? `sys:${name}`;

function parseStyle(css: string): WordStyle | null {
  const s: WordStyle = {};
  for (const decl of css.split(";")) {
    if (!decl.trim()) continue;
    const m = /^\s*(color|font-family|font-size)\s*:\s*(.+?)\s*$/.exec(decl);
    if (!m) return null;
    const v = m[2];
    if (m[1] === "color") {
      if (!HEX.test(v.toLowerCase())) return null;
      s.color = v.toLowerCase();
    } else if (m[1] === "font-family") {
      const name = /^'(.*)'$/.exec(v)?.[1] ?? v;
      if (!FONT_NAME.test(name)) return null;
      s.font = fontId(name);
    } else {
      const n = Number(/^(\d+(?:\.\d+)?)em$/.exec(v)?.[1]);
      if (!(n >= MIN_EM && n <= MAX_EM)) return null;
      s.size = n;
    }
  }
  return Object.keys(s).length ? s : null;
}

/** The `style` attribute for `s`; empty when it styles nothing. */
function styleAttr(s: WordStyle): string {
  const d: string[] = [];
  if (s.color && HEX.test(s.color)) d.push(`color:${s.color}`);
  if (s.font && FONT_NAME.test(fontName(s.font))) d.push(`font-family:'${fontName(s.font)}'`);
  if (s.size && s.size >= MIN_EM && s.size <= MAX_EM) d.push(`font-size:${s.size}em`);
  return d.join(";");
}

/** CSS that shows `s` in Mara (its own font faces; a missing installed font falls back). */
export function wordCss(s: WordStyle): string {
  const d: string[] = [];
  if (s.color) d.push(`color:${s.color}`);
  if (s.font) d.push(`font-family:${fontFamily(s.font)}`);
  if (s.size) d.push(`font-size:${s.size}em`);
  return d.join(";");
}

function runs(text: string, tree: Tree): Run[] {
  const out: Run[] = [];
  for (const m of text.matchAll(SPAN)) {
    const from = m.index ?? 0;
    const style = parseStyle(m[1]);
    if (!style || inCode(tree, from)) continue;
    const to = from + m[0].length;
    const close = to - "</span>".length;
    out.push({ from, open: close - m[2].length, close, to, style });
  }
  return out;
}

/** The edits that apply `change` to the words in [from, to): per line, one span over the
 *  highlight and every styled run it touches (their whole runs, restyled together, never
 *  nested); a span left with no style goes. Edits are in `text`'s positions; anchor and
 *  head are the highlight afterwards, over the same words. Null for an empty highlight. */
export function restyleWords(
  text: string,
  from: number,
  to: number,
  change: WordChange,
): { changes: { from: number; to: number; insert: string }[]; anchor: number; head: number } | null {
  if (from >= to) return null;
  const all = runs(text, parseMarkdown(text));
  const changes: { from: number; to: number; insert: string }[] = [];
  let delta = 0;
  let anchor = -1;
  let head = -1;
  for (let start = text.lastIndexOf("\n", from - 1) + 1; start <= to; ) {
    const nl = text.indexOf("\n", start);
    const end = nl < 0 ? text.length : nl;
    const a = Math.max(from, start);
    const b = Math.min(to, end);
    if (b > a) {
      const touched = all.filter((r) => r.from < b && r.to > a);
      const A = Math.min(a, ...touched.map((r) => r.from));
      const B = Math.max(b, ...touched.map((r) => r.to));
      let words = "";
      let pos = A;
      for (const r of touched) {
        words += text.slice(pos, r.from) + text.slice(r.open, r.close);
        pos = r.to;
      }
      words += text.slice(pos, B);
      const style: WordStyle = Object.assign({}, ...touched.map((r) => r.style));
      for (const k of ["color", "font", "size"] as const) {
        if (!(k in change)) continue;
        const v = change[k];
        if (v === null || v === undefined) delete style[k];
        else (style as Record<string, unknown>)[k] = v;
      }
      const attr = styleAttr(style);
      const opening = attr ? `<span style="${attr}">` : "";
      const insert = attr ? `${opening}${words}</span>` : words;
      if (anchor < 0) anchor = A + delta + opening.length;
      head = A + delta + opening.length + words.length;
      if (insert !== text.slice(A, B)) changes.push({ from: A, to: B, insert });
      delta += insert.length - (B - A);
    }
    if (nl < 0 || end >= to) break;
    start = end + 1;
  }
  return anchor < 0 ? { changes, anchor: from, head: to } : { changes, anchor, head };
}
