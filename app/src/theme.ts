// Appearance (plan 0022): a colour theme and an optional sidebar emblem, per device. A theme
// is a base (system, light or dark sets in styles.css) plus any of the six interface
// colours overridden as inline custom properties on <html>. Note content isn't themed.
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
  emblem: string | null;
}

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

function load(): Theme {
  const t: Theme = { base: "system", colors: {}, emblem: null };
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Theme>;
    if (v.base === "light" || v.base === "dark") t.base = v.base;
    for (const [name] of COLORS) {
      const c = v.colors?.[name];
      if (typeof c === "string" && HEX.test(c)) t.colors[name] = c;
    }
    if (typeof v.emblem === "string" && IMAGE.test(v.emblem)) t.emblem = v.emblem;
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
  const img = $<HTMLImageElement>("emblem");
  img.hidden = !theme.emblem;
  if (theme.emblem) img.src = theme.emblem;
  else img.removeAttribute("src");
}

/** The colour in use now, as `#rrggbb` (the base's, unless overridden). */
function current(name: ColorName): string {
  return theme.colors[name] ?? getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim();
}

function same(a: Theme["colors"], b: Theme["colors"]): boolean {
  return COLORS.every(([n]) => (a[n] ?? "") === (b[n] ?? ""));
}

/** Shrink a chosen picture to at most 320 px on its long side, as a small data URL. Drawing
 *  it keeps only pixels (no metadata, no scripts in odd formats). */
async function emblemFrom(file: File): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const k = Math.min(1, 320 / Math.max(img.naturalWidth, img.naturalHeight));
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(img.naturalWidth * k));
    c.height = Math.max(1, Math.round(img.naturalHeight * k));
    c.getContext("2d")!.drawImage(img, 0, 0, c.width, c.height);
    // WebP where the webview can write it (keeps transparency, small); PNG otherwise.
    return c.toDataURL("image/webp", 0.9);
  } finally {
    URL.revokeObjectURL(url);
  }
}

export function initAppearance(): void {
  const panel = $("appearance-panel");
  const presets = $("theme-presets");
  const rows = $("theme-colors");
  const input = $<HTMLInputElement>("emblem-input");
  const remove = $<HTMLButtonElement>("emblem-remove");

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
    remove.hidden = !theme.emblem;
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
  $("emblem-choose").addEventListener("click", () => input.click());
  input.addEventListener("change", async () => {
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    try {
      const before = theme.emblem;
      theme.emblem = await emblemFrom(file);
      if (!save()) {
        theme.emblem = before;
        toast("That image is too large to keep");
        return;
      }
      applyTheme();
      render();
    } catch {
      toast("Couldn't open that image");
    }
  });
  remove.addEventListener("click", () => {
    theme.emblem = null;
    update();
  });
  // The colour popover opens from here: pressing in it keeps this panel open.
  dismissable(panel, "#appearance-panel, #appearance-button, #color-panel", () => (panel.hidden = true));
}
