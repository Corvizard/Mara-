// The "⋯" menu in the header (plan 0019): the note's less frequent settings and actions,
// so the header keeps one button for them: page size, grid snapping, export.
import { showGrid } from "./canvas";
import { $, toast } from "./dom";
import { exportMarkdown, exportPng } from "./export";
import { gridOn, setGrid } from "./grid";

const menu = $("more-panel");
const button = $("more-button");
const gridItem = $("grid-toggle");

const close = (): void => {
  menu.hidden = true;
};

/** Turn grid snapping on or off (the menu, or the G key). */
export function toggleGrid(): void {
  setGrid(!gridOn());
  gridItem.setAttribute("aria-checked", String(gridOn()));
  showGrid();
  toast(gridOn() ? "Snap to grid: on (hold Alt to place freely)" : "Snap to grid: off");
}

export function initNoteMenu(): void {
  gridItem.setAttribute("aria-checked", String(gridOn()));
  button.addEventListener("click", () => {
    menu.hidden = !menu.hidden;
  });
  // Page size… opens its own panel (page.ts listens to the same button).
  $("page-button").addEventListener("click", close);
  gridItem.addEventListener("click", () => {
    toggleGrid();
    close();
  });
  $("export-png").addEventListener("click", () => {
    close();
    void exportPng();
  });
  $("export-md").addEventListener("click", () => {
    close();
    void exportMarkdown();
  });
  // Close on a press anywhere else, or Escape.
  document.addEventListener(
    "pointerdown",
    (e) => {
      if (!menu.hidden && !(e.target as HTMLElement).closest("#more-panel, #more-button")) close();
    },
    true,
  );
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") close();
  });
}
