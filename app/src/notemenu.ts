// The "⋯" menu in the header (plan 0019): the note's less frequent settings and actions,
// so the header keeps one button for them: page size, grid snapping, export.
import { $, dismissable, toast } from "./dom";
import { exportMarkdown } from "./export";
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
  const alt = matchMedia("(pointer: fine)").matches ? " (hold Alt to place freely)" : "";
  toast(gridOn() ? `Snap to grid: on${alt}` : "Snap to grid: off");
}

export function initNoteMenu(): void {
  gridItem.setAttribute("aria-checked", String(gridOn()));
  button.addEventListener("click", () => {
    menu.hidden = !menu.hidden;
  });
  // Page size… opens its own panel (page.ts listens to the same button).
  $("page-button").addEventListener("click", close);
  // Appearance… opens its own panel (theme.ts).
  $("appearance-button").addEventListener("click", close);
  gridItem.addEventListener("click", () => {
    toggleGrid();
    close();
  });
  // Export as PNG… opens its own panel (export.ts).
  $("export-png").addEventListener("click", close);
  $("export-md").addEventListener("click", () => {
    close();
    void exportMarkdown();
  });
  dismissable(menu, "#more-panel, #more-button", close);
}
