// Appearance (plan 0022): a colour theme and optional backdrop pictures, per device. A
// theme is a base (system, light or dark sets in styles.css) plus any of the six interface
// colours overridden as inline custom properties on <html>. Note content isn't themed.
import { adjustBackdrop, applyBackdrops, type Backdrop, FITS, PARTS } from "./backdrop";
import { openColorPanel } from "./colorpanel";
import { $, dismissable, toast } from "./dom";

const KEY = "mara.theme";
const COLORS = [
  ["bg", "Background"],
  ["panel", "Panels"],
  ["fg", "Text"],
  ["muted", "Quiet text"],
  ["line", "Lines"],
  ["accent", "Accent"],
] as const;
type ColorName = (typeof COLORS)[number][0];
type Base = "system" | "light" | "dark";

interface Theme {
  base: Base;
  colors: Partial<Record<ColorName, string>>;
  /** Each part named by at most one picture (`load` keeps the first). */
  backdrops: Backdrop[];
}

const MAX_PICTURES = PARTS.length;

const PRESETS: { name: string; base: Base; colors: Theme["colors"] }[] = [
  { name: "System", base: "system", colors: {} },
  { name: "Light", base: "light", colors: {} },
  { name: "Dark", base: "dark", colors: {} },
  {
    name: "Sepia",
    base: "light",
    colors: { bg: "#f5efe3", panel: "#ebe3d3", fg: "#3b3127", muted: "#8c7d6b", line: "#d8ccb6", accent: "#b0623a" },
  },
  {
    name: "Midnight",
    base: "dark",
    colors: { bg: "#12151f", panel: "#1a1e2b", fg: "#e3e6f0", muted: "#7d8499", line: "#2c3245", accent: "#8aa4ff" },
  },
  {
    name: "Forest",
    base: "dark",
    colors: { bg: "#161c18", panel: "#1d2520", fg: "#e2ebe4", muted: "#7f9086", line: "#2f3b33", accent: "#6cc28e" },
  },
];

const HEX = /^#[0-9a-f]{6}$/i;
const IMAGE = /^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/;

const num = (v: unknown, lo: number, hi: number, d: number): number =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : d;

function loadBackdrop(v: Partial<Backdrop> | null | undefined): Backdrop | null {
  if (!v || typeof v.image !== "string" || !IMAGE.test(v.image)) return null;
  return {
    image: v.image,
    parts: PARTS.map(([p]) => p).filter((p) => Array.isArray(v.parts) && v.parts.includes(p)),
    fit: FITS.some(([f]) => f === v.fit) ? v.fit! : "cover",
    opacity: num(v.opacity, 0.05, 1, 0.35),
    x: num(v.x, -2, 2, 0),
    y: num(v.y, -2, 2, 0),
    scale: num(v.scale, 0.1, 10, 1),
  };
}

function load(): Theme {
  const t: Theme = { base: "system", colors: {}, backdrops: [] };
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Theme>;
    if (v.base === "light" || v.base === "dark") t.base = v.base;
    for (const [name] of COLORS) {
      const c = v.colors?.[name];
      if (typeof c === "string" && HEX.test(c)) t.colors[name] = c;
    }
    // `backdrop` (one picture) was the first form, on 2026-12-07 builds only.
    const old = v as { backdrop?: Partial<Backdrop> };
    const list = Array.isArray(v.backdrops) ? v.backdrops : old.backdrop ? [old.backdrop] : [];
    const used = new Set<string>();
    for (const raw of list.slice(0, MAX_PICTURES)) {
      const b = loadBackdrop(raw);
      if (!b) continue;
      b.parts = b.parts.filter((p) => !used.has(p));
      b.parts.forEach((p) => used.add(p));
      t.backdrops.push(b);
    }
  } catch {
    // A damaged entry falls back to the default look.
  }
  return t;
}

let theme = load();

function save(): boolean {
  try {
    localStorage.setItem(KEY, JSON.stringify(theme));
    return true;
  } catch {
    return false;
  }
}

/** Put the theme on the page. Called at start, before the first paint. */
export function applyTheme(): void {
  const root = document.documentElement;
  if (theme.base === "system") root.removeAttribute("data-theme");
  else root.dataset.theme = theme.base;
  for (const [name] of COLORS) {
    const c = theme.colors[name];
    if (c) root.style.setProperty(`--${name}`, c);
    else root.style.removeProperty(`--${name}`);
  }
  applyBackdrops(theme.backdrops);
}

/** The colour in use now, as `#rrggbb` (the base's, unless overridden). */
function current(name: ColorName): string {
  return theme.colors[name] ?? getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim();
}

function same(a: Theme["colors"], b: Theme["colors"]): boolean {
  return COLORS.every(([n]) => (a[n] ?? "") === (b[n] ?? ""));
}

/** Shrink a chosen picture to at most 1920 px on its long side (enough to fill a window), as
 *  a data URL. Drawing it keeps only pixels (no metadata, no scripts in odd formats). */
async function imageFrom(file: File): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const k = Math.min(1, 1920 / Math.max(img.naturalWidth, img.naturalHeight));
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(img.naturalWidth * k));
    c.height = Math.max(1, Math.round(img.naturalHeight * k));
    c.getContext("2d")!.drawImage(img, 0, 0, c.width, c.height);
    // WebP where the webview can write it (keeps transparency, small); PNG otherwise.
    return c.toDataURL("image/webp", 0.85);
  } finally {
    URL.revokeObjectURL(url);
  }
}

export function initAppearance(): void {
  const panel = $("appearance-panel");
  const presets = $("theme-presets");
  const rows = $("theme-colors");
  const input = $<HTMLInputElement>("backdrop-input");
  const list = $("backdrop-list");
  const controls = $("backdrop-controls");
  /** The picture being edited (index into theme.backdrops), and whether the file input
   *  replaces it instead of adding one. */
  let sel = 0;
  let replacing = false;
  const picked = (): Backdrop | undefined => theme.backdrops[sel];
  const partsRow = $("backdrop-parts");
  const fitRow = $("backdrop-fit");
  const opacity = $<HTMLInputElement>("backdrop-opacity");

  /** A row of toggle buttons; `pressed` says which look pressed. */
  const chips = <T extends string>(list: [T, string][], pressed: (v: T) => boolean, click: (v: T) => void): HTMLButtonElement[] =>
    list.map(([v, label]) => {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = label;
      b.setAttribute("aria-pressed", String(pressed(v)));
      b.addEventListener("click", () => click(v));
      return b;
    });

  const render = (): void => {
    presets.replaceChildren(
      ...PRESETS.map((p) => {
        const b = document.createElement("button");
        b.type = "button";
        b.textContent = p.name;
        b.setAttribute("aria-pressed", String(theme.base === p.base && same(theme.colors, p.colors)));
        b.addEventListener("click", () => {
          theme.base = p.base;
          theme.colors = { ...p.colors };
          update();
        });
        return b;
      }),
    );
    rows.replaceChildren(
      ...COLORS.map(([name, label]) => {
        const row = document.createElement("div");
        row.className = "theme-row";
        const swatch = document.createElement("button");
        swatch.type = "button";
        swatch.className = "theme-swatch";
        swatch.style.background = current(name);
        swatch.title = `Change ${label.toLowerCase()}`;
        swatch.addEventListener("click", () =>
          openColorPanel(swatch, current(name), (c) => {
            theme.colors[name] = c;
            update();
          }),
        );
        const reset = document.createElement("button");
        reset.type = "button";
        reset.className = "theme-reset";
        reset.textContent = "Reset";
        reset.hidden = !theme.colors[name];
        reset.addEventListener("click", () => {
          delete theme.colors[name];
          update();
        });
        const text = document.createElement("span");
        text.textContent = label;
        row.append(swatch, text, reset);
        return row;
      }),
    );
    sel = Math.min(sel, Math.max(0, theme.backdrops.length - 1));
    const thumbs = theme.backdrops.map((b, i) => {
      const t = document.createElement("button");
      t.type = "button";
      t.className = "backdrop-thumb";
      t.style.backgroundImage = `url("${b.image}")`;
      t.title = `Picture ${i + 1}`;
      t.setAttribute("aria-label", `Picture ${i + 1}`);
      t.setAttribute("aria-pressed", String(i === sel));
      t.addEventListener("click", () => {
        sel = i;
        render();
      });
      return t;
    });
    const add = document.createElement("button");
    add.type = "button";
    add.id = "backdrop-add";
    add.textContent = theme.backdrops.length ? "+ Add" : "Choose image…";
    add.hidden = theme.backdrops.length >= MAX_PICTURES;
    add.addEventListener("click", () => {
      replacing = false;
      input.click();
    });
    list.replaceChildren(...thumbs, add);
    const bd = picked();
    controls.hidden = !bd;
    if (!bd) return;
    partsRow.replaceChildren(
      ...chips(PARTS, (p) => bd.parts.includes(p), (p) => {
        if (bd.parts.includes(p)) bd.parts = bd.parts.filter((q) => q !== p);
        else {
          // One picture per part: ticking it here takes it from the picture that had it.
          for (const other of theme.backdrops) other.parts = other.parts.filter((q) => q !== p);
          bd.parts.push(p);
        }
        update();
      }),
    );
    PARTS.forEach(([p], i) => {
      const owner = theme.backdrops.findIndex((o) => o !== bd && o.parts.includes(p));
      if (owner >= 0) partsRow.children[i].setAttribute("title", `Shows picture ${owner + 1}; tick to show this one instead`);
    });
    fitRow.replaceChildren(
      ...chips(FITS, (f) => bd.fit === f, (f) => {
        bd.fit = f;
        update();
      }),
    );
    opacity.value = String(bd.opacity);
  };

  const update = (): void => {
    save();
    applyTheme();
    render();
  };

  $("appearance-button").addEventListener("click", () => {
    panel.hidden = !panel.hidden;
    if (!panel.hidden) render();
  });
  input.addEventListener("change", async () => {
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    try {
      const before = theme.backdrops.map((b) => ({ ...b, parts: [...b.parts] }));
      const image = await imageFrom(file);
      const bd = picked();
      if (replacing && bd) {
        bd.image = image; // the new picture keeps this one's settings
      } else {
        // A new picture starts on the first part no other picture shows (the first one on
        // the sidebar), or on none.
        const free = PARTS.map(([p]) => p).find((p) => !theme.backdrops.some((b) => b.parts.includes(p)));
        theme.backdrops.push({ image, parts: free ? [free] : [], fit: "cover", opacity: 0.35, x: 0, y: 0, scale: 1 });
        sel = theme.backdrops.length - 1;
      }
      if (!save()) {
        theme.backdrops = before;
        toast("That image is too large to keep");
        return;
      }
      applyTheme();
      render();
    } catch {
      toast("Couldn't open that image");
    }
  });
  $("backdrop-change").addEventListener("click", () => {
    replacing = true;
    input.click();
  });
  $("backdrop-remove").addEventListener("click", () => {
    theme.backdrops.splice(sel, 1);
    update();
  });
  opacity.addEventListener("input", () => {
    const bd = picked();
    if (!bd) return;
    bd.opacity = Number(opacity.value);
    applyBackdrops(theme.backdrops);
  });
  opacity.addEventListener("change", () => save());
  $("backdrop-adjust-button").addEventListener("click", () => {
    const bd = picked();
    if (!bd) return;
    panel.hidden = true;
    adjustBackdrop(bd, () => save());
  });
  // The colour popover opens from here: pressing in it keeps this panel open.
  dismissable(panel, "#appearance-panel, #appearance-button, #color-panel", () => (panel.hidden = true));
}
