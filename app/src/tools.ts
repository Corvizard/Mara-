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

export function initTools(): void {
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
