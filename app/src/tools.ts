// Current tool, ink colour and width, and the floating toolbar.
import { $ } from "./dom";

export type Tool = "select" | "draw" | "erase";

export const tools = { tool: "select" as Tool, color: "fg", width: 4 };

const bar = $("tools");

function mark(attr: string, value: string): void {
  for (const b of bar.querySelectorAll<HTMLButtonElement>(`[data-${attr}]`)) {
    b.classList.toggle("active", b.dataset[attr] === value);
  }
}

export function setTool(tool: Tool): void {
  tools.tool = tool;
  $("surface").dataset.tool = tool;
  mark("tool", tool);
}

/* Custom colours (plan 0015): the system picker; the last few picks become swatches. They
   are a per-device convenience, so localStorage is enough. */
const RECENT_KEY = "mara.recentColors";
const MAX_RECENT = 4;

function loadRecent(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((c) => /^#[0-9a-f]{6}$/.test(c)).slice(0, MAX_RECENT) : [];
  } catch {
    return [];
  }
}

function showRecent(list: string[]): void {
  $("recent-colors").replaceChildren(
    ...list.map((c) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "swatch";
      b.dataset.color = c;
      b.title = c;
      b.style.background = c;
      return b;
    }),
  );
}

/** A colour from the picker: remember it and use it like a swatch (ink, or text in text mode). */
function pickCustom(c: string): void {
  const list = [c, ...loadRecent().filter((x) => x !== c)].slice(0, MAX_RECENT);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  } catch {
    // storage unavailable: the swatch still works for this session
  }
  showRecent(list);
  $("recent-colors").querySelector<HTMLButtonElement>(`[data-color="${c}"]`)?.click();
}

export function initTools(): void {
  showRecent(loadRecent());
  const picker = $<HTMLInputElement>("color-pick");
  picker.addEventListener("change", () => pickCustom(picker.value.toLowerCase()));
  bar.addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest("button");
    if (!b) return;
    if (b.dataset.tool) setTool(b.dataset.tool as Tool);
    // In text mode the swatches colour text instead (textbar.ts).
    if (b.dataset.color && !bar.classList.contains("text-mode")) {
      tools.color = b.dataset.color;
      mark("color", tools.color);
      setTool("draw");
    }
    if (b.dataset.width) {
      tools.width = Number(b.dataset.width);
      mark("width", b.dataset.width);
      setTool("draw");
    }
  });
  for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-color]")) {
    b.style.background = b.dataset.color === "fg" ? "var(--fg)" : b.dataset.color!;
  }
  setTool("select");
  mark("color", tools.color);
  mark("width", String(tools.width));
}
