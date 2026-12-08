// Export the open note as a PNG or a Markdown file (plan 0019, ADR 0021). The page makes
// the bytes; Rust asks where to save them (export.rs).
import { invoke } from "@tauri-apps/api/core";
import { canvasPicture } from "./backdrop";
import { exportLayout, type Box } from "./canvas";
import type { Item } from "./doc";
import { $, dismissable, toast } from "./dom";

/* ------------------------------------------------------------- markdown --- */

/** Reading order: rows top to bottom, each row left to right. Items join a row while they
 *  overlap its band (the part every item in the row shares) by at least half of the
 *  smaller height, so a box a few units higher than its neighbour doesn't jump ahead of
 *  it, and a tall box beside a stack doesn't swallow the stack into one row. */
export function readingOrder<T extends { box: Box }>(list: T[]): T[] {
  const byTop = [...list].sort((a, b) => a.box.y - b.box.y || a.box.x - b.box.x);
  const rows: T[][] = [];
  let band = { top: 0, bottom: 0 };
  for (const it of byTop) {
    const top = it.box.y;
    const bottom = it.box.y + it.box.h;
    const row = rows.at(-1);
    const overlap = Math.min(bottom, band.bottom) - Math.max(top, band.top);
    if (row && overlap > 0 && overlap >= Math.min(it.box.h, band.bottom - band.top) / 2) {
      row.push(it);
      band = { top: Math.max(top, band.top), bottom: Math.min(bottom, band.bottom) };
    } else {
      rows.push([it]);
      band = { top, bottom };
    }
  }
  return rows.flatMap((r) => r.sort((a, b) => a.box.x - b.box.x));
}

/** One item as Markdown: text as written, links as links, media as a placeholder line
 *  (user, 2026-12-06). */
function itemMarkdown(m: Item): string {
  const name = (m.get("name") as string | undefined)?.replace(/[[\]]/g, "");
  switch (m.get("kind")) {
    case "text":
      return String(m.get("text") ?? "").trim();
    case "link": {
      const url = m.get("url") as string;
      return `[${url}](${url})`;
    }
    case "image":
      return "[image]";
    case "video":
      return "[video]";
    case "audio":
      return name ? `[audio: ${name}]` : "[audio]";
    case "file":
      return name ? `[file: ${name}]` : "[file]";
    default:
      return "";
  }
}

/** The note as Markdown: its title as a heading, then its items in reading order.
 *  Drawings have no Markdown form and are left out. */
export function noteMarkdown(title: string, items: { m: Item; box: Box }[]): string {
  const parts = readingOrder(items)
    .map((it) => itemMarkdown(it.m))
    .filter(Boolean);
  if (title.trim()) parts.unshift(`# ${title.trim()}`);
  return parts.join("\n\n") + "\n";
}

/* ------------------------------------------------------------------ png --- */

/** Largest side, and largest area, of an exported picture (canvas limits differ per
 *  webview; these are safe on all of ours). */
const MAX_SIDE = 8192;
const MAX_PIXELS = 32e6;

async function dataUrl(url: string): Promise<string> {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${res.status}`);
  const blob = await res.blob();
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(r.result as string);
    r.onerror = () => reject(r.error);
    r.readAsDataURL(blob);
  });
}

let cssCache: string | null = null;

/** The app's stylesheets as text, with their files (the bundled fonts) inlined: a picture
 *  drawn from an SVG may not load anything. */
async function inlineCss(): Promise<string> {
  if (cssCache) return cssCache;
  let all = "";
  for (const sheet of document.styleSheets) {
    let css = "";
    try {
      for (const rule of sheet.cssRules) css += rule.cssText + "\n";
    } catch {
      continue; // another origin's sheet: not ours
    }
    const base = sheet.href ?? location.href;
    const urls = new Set([...css.matchAll(/url\("?([^")]+)"?\)/g)].map((m) => m[1]).filter((u) => !u.startsWith("data:")));
    for (const u of urls) {
      const inline = await dataUrl(new URL(u, base).href).catch(() => "");
      css = css.replaceAll(u, inline);
    }
    all += css;
  }
  cssCache = all;
  return all;
}

/** A video's current frame (its still) as a picture, or null if none is shown yet. */
function frameOf(v: HTMLVideoElement): string | null {
  if (!v.videoWidth) return null;
  const c = document.createElement("canvas");
  c.width = v.videoWidth;
  c.height = v.videoHeight;
  c.getContext("2d")!.drawImage(v, 0, 0);
  try {
    return c.toDataURL("image/png");
  } catch {
    return null;
  }
}

/** A copy of the canvas's items and drawings as they look now, made self-contained:
 *  pictures inlined, selection and handles removed, players reduced to their stills. */
async function snapshot(): Promise<{ items: HTMLElement; ink: SVGElement }> {
  const srcItems = $("items");
  const items = srcItems.cloneNode(true) as HTMLElement;
  const ink = $("ink").cloneNode(true) as SVGElement;
  ink.querySelector("#ink-live")?.remove();
  ink.querySelectorAll(".selected").forEach((p) => p.classList.remove("selected"));
  items.querySelectorAll(".selected, .editing, .outside").forEach((e) => e.classList.remove("selected", "editing", "outside"));
  items.querySelectorAll(".handle, .rotate, .bend, .link-open, .media-play, iframe").forEach((e) => e.remove());

  // Videos and canvases can't be serialised: replace them with pictures of their frames.
  const srcVideos = [...srcItems.querySelectorAll("video")];
  [...items.querySelectorAll("video")].forEach((v, i) => {
    const src = srcVideos[i] && frameOf(srcVideos[i]);
    if (!src) return v.remove();
    const img = document.createElement("img");
    img.src = src;
    img.className = v.className;
    img.setAttribute("style", v.getAttribute("style") ?? "");
    v.replaceWith(img);
  });
  const srcCanvases = [...srcItems.querySelectorAll("canvas")];
  [...items.querySelectorAll("canvas")].forEach((c, i) => {
    const img = document.createElement("img");
    try {
      img.src = srcCanvases[i].toDataURL("image/png");
    } catch {
      return c.remove();
    }
    img.className = c.className;
    img.setAttribute("style", c.getAttribute("style") ?? "");
    c.replaceWith(img);
  });
  // Pictures from the note (mara://) or the web: inlined, or left out if unreachable
  // (a web picture without CORS, or offline).
  await Promise.all(
    [...items.querySelectorAll("img")].map(async (img) => {
      const src = img.getAttribute("src") ?? "";
      if (!src || src.startsWith("data:")) return;
      try {
        img.src = await dataUrl(img.src);
      } catch {
        img.remove();
      }
    }),
  );
  return { items, ink };
}

/** What goes behind the note in a PNG (plan 0024): nothing, the theme's background
 *  colour, or that colour with the canvas's backdrop picture over it. */
export type ExportBackground = "none" | "colour" | "backdrop";

/** The open note as a PNG: the page, or everything on it plus a margin, at up to twice
 *  its size, on `bg`. The note is drawn by the webview itself from an SVG `foreignObject`
 *  copy of the canvas (spike, plan 0019 Log), on nothing; the background goes under it. */
export async function notePng(a: Box, bg: ExportBackground = "colour"): Promise<Blob | null> {
  const k = Math.min(2, MAX_SIDE / a.w, MAX_SIDE / a.h, Math.sqrt(MAX_PIXELS / (a.w * a.h)));
  const W = Math.max(1, Math.round(a.w * k));
  const H = Math.max(1, Math.round(a.h * k));
  const css = await inlineCss();
  const { items, ink } = await snapshot();

  // The same element tree the stylesheet expects (#surface > #world > #items, #ink), with
  // the theme's variables and the page's font settled on the root.
  const root = document.createElement("div");
  const vars = new Set(css.match(/--[\w-]+(?=\s*:)/g) ?? []);
  const live = getComputedStyle(document.documentElement);
  const body = getComputedStyle(document.body);
  let rootStyle = `width:${W}px;height:${H}px;overflow:hidden;position:relative;font-family:${body.fontFamily};font-size:${body.fontSize};color:var(--fg);background:none;`;
  for (const v of vars) rootStyle += `${v}:${live.getPropertyValue(v)};`;
  root.setAttribute("style", rootStyle);
  const style = document.createElement("style");
  style.textContent = css;
  const surface = document.createElement("div");
  surface.id = "surface";
  surface.setAttribute("style", "position:absolute;inset:0;background:none;overflow:hidden;");
  const world = document.createElement("div");
  world.id = "world";
  world.setAttribute("style", `transform:scale(${k}) translate(${-a.x}px, ${-a.y}px);`);
  world.append(items, ink);
  surface.append(world);
  root.append(style, surface);

  const xhtml = new XMLSerializer().serializeToString(root);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}"><foreignObject x="0" y="0" width="${W}" height="${H}">${xhtml}</foreignObject></svg>`;
  const img = new Image();
  img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  await img.decode();
  const canvas = document.createElement("canvas");
  canvas.width = W;
  canvas.height = H;
  await drawSettled(canvas, img);
  if (bg === "none") return new Promise((resolve) => canvas.toBlob(resolve, "image/png"));

  const out = document.createElement("canvas");
  out.width = W;
  out.height = H;
  const g = out.getContext("2d")!;
  g.fillStyle = live.getPropertyValue("--bg").trim() || "#fff";
  g.fillRect(0, 0, W, H);
  const pic = bg === "backdrop" ? canvasPicture() : null;
  if (pic) await drawPicture(g, W, H, k, pic);
  g.drawImage(canvas, 0, 0);
  return new Promise((resolve) => out.toBlob(resolve, "image/png"));
}

/** The canvas's backdrop over a W × H export made at scale `k`: its Fit applies to the
 *  export (Tile keeps its on-screen tile size, times `k`), with its offset, zoom and
 *  opacity, so it looks as on screen without depending on the window. */
async function drawPicture(
  g: CanvasRenderingContext2D,
  W: number,
  H: number,
  k: number,
  { b, w: sw, h: sh }: NonNullable<ReturnType<typeof canvasPicture>>,
): Promise<void> {
  const img = new Image();
  img.src = b.image;
  await img.decode();
  const fit = b.fit === "cover" ? Math.max(W / sw, H / sh) : b.fit === "contain" ? Math.min(W / sw, H / sh) : k;
  const [w, h] = [sw * fit * b.scale, sh * fit * b.scale];
  const [x, y] = [W / 2 + b.x * W - w / 2, H / 2 + b.y * H - h / 2];
  g.globalAlpha = b.opacity;
  if (b.fit === "tile") {
    const pattern = g.createPattern(img, "repeat")!;
    pattern.setTransform(new DOMMatrix().translate(x, y).scale(w / sw, h / sh));
    g.fillStyle = pattern;
    g.fillRect(0, 0, W, H);
  } else g.drawImage(img, x, y, w, h);
  g.globalAlpha = 1;
}

/** How long a drawing must stay unchanged to count as finished, and the most to wait. */
const SETTLE_MS = 200;
const SETTLE_MAX_MS = 5000;

/** Draw `img` on `canvas` until the result stops changing. WebKit only starts decoding
 *  the pictures inside an SVG image when it is first drawn, and finishes later: the first
 *  draw misses large ones, and waiting without drawing doesn't help (plan 0019 Log). Each
 *  pass is compared through a small copy, so the check stays cheap for big pictures. */
async function drawSettled(canvas: HTMLCanvasElement, img: HTMLImageElement): Promise<void> {
  const g = canvas.getContext("2d")!;
  const s = Math.min(1, 256 / Math.max(canvas.width, canvas.height));
  const probe = document.createElement("canvas");
  probe.width = Math.max(1, Math.round(canvas.width * s));
  probe.height = Math.max(1, Math.round(canvas.height * s));
  const pg = probe.getContext("2d", { willReadFrequently: true })!;
  const start = performance.now();
  let last = NaN;
  let since = start;
  while (performance.now() - start < SETTLE_MAX_MS) {
    g.clearRect(0, 0, canvas.width, canvas.height);
    g.drawImage(img, 0, 0);
    pg.clearRect(0, 0, probe.width, probe.height);
    pg.drawImage(canvas, 0, 0, probe.width, probe.height);
    const d = pg.getImageData(0, 0, probe.width, probe.height).data;
    let h = 2166136261; // FNV-1a over the pixels
    for (let i = 0; i < d.length; i += 4) h = Math.imul(h ^ (d[i] | (d[i + 1] << 8) | (d[i + 2] << 16)), 16777619);
    if (h !== last) {
      last = h;
      since = performance.now();
    } else if (performance.now() - since >= SETTLE_MS) return;
    await new Promise((r) => setTimeout(r, 16)); // not rAF: it pauses in a hidden window
  }
}

/* --------------------------------------------------------------- saving --- */

/** Ask where to save `bytes` (suggesting `name`) and save them. */
async function save(name: string, bytes: Uint8Array): Promise<void> {
  const saved = await invoke<string | null>("export_save", bytes, { headers: { "x-name": encodeURIComponent(name) } });
  if (saved) toast(`Saved ${saved}`);
}

const fileTitle = (title: string): string => title.trim() || "Untitled";

export async function exportMarkdown(): Promise<void> {
  const layout = exportLayout();
  if (!layout) return;
  const md = noteMarkdown(layout.note.title, layout.items);
  try {
    await save(`${fileTitle(layout.note.title)}.md`, new TextEncoder().encode(md));
  } catch (e) {
    toast(`Couldn't export: ${e}`);
  }
}

export async function exportPng(bg: ExportBackground): Promise<void> {
  const layout = exportLayout();
  if (!layout) return;
  if (!layout.area) return toast("Nothing to export: the note is empty");
  try {
    const png = await notePng(layout.area, bg);
    if (!png) throw new Error("the picture couldn't be made");
    await save(`${fileTitle(layout.note.title)}.png`, new Uint8Array(await png.arrayBuffer()));
  } catch (e) {
    toast(`Couldn't export: ${e}`);
  }
}

/* ---------------------------------------------------------------- panel --- */

const BG_KEY = "mara.exportBackground";

/** Export as PNG…: a small panel to pick the background (remembered on this device; Backdrop
 *  only while the canvas shows a picture), then Export. */
export function initExportPanel(): void {
  const panel = $("export-panel");
  const choices = [...panel.querySelectorAll<HTMLButtonElement>("[data-bg]")];
  const backdrop = choices.find((c) => c.dataset.bg === "backdrop")!;
  let bg = (localStorage.getItem(BG_KEY) as ExportBackground | null) ?? "colour";
  const show = (): void => {
    backdrop.hidden = !canvasPicture();
    if (!["none", "colour", "backdrop"].includes(bg) || (bg === "backdrop" && backdrop.hidden)) bg = "colour";
    for (const c of choices) c.setAttribute("aria-pressed", String(c.dataset.bg === bg));
  };
  $("export-png").addEventListener("click", () => {
    panel.hidden = false;
    show();
  });
  for (const c of choices)
    c.addEventListener("click", () => {
      bg = c.dataset.bg as ExportBackground;
      localStorage.setItem(BG_KEY, bg);
      show();
    });
  $("export-go").addEventListener("click", () => {
    panel.hidden = true;
    void exportPng(bg);
  });
  dismissable(panel, "#export-panel, #export-png", () => (panel.hidden = true));
}
