// Markdown inside a text box (plan 0018, ADR 0019): live preview. One function turns a
// box's text into line classes and marked ranges; the editor (editor.ts) and the static
// view of every other box both use it. Markup that only marks formatting (`md-hide`:
// `**`, `#`, `>`, a link's URL...) is hidden, except on the line being typed on
// (user, 2026-11-30); list bullets, checkboxes and table pipes stay visible.
import type { Tree } from "@lezer/common";
import { GFM, parser as commonmark } from "@lezer/markdown";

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
