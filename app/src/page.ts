// The "Page" panel: give the open note a fixed page size, or make it infinite (plan 0007).
import { fitView, outsideCount } from "./canvas";
import type { NoteDoc, Page } from "./doc";
import { $, toast } from "./dom";

const panel = $("page-panel");
const wIn = $<HTMLInputElement>("page-w");
const hIn = $<HTMLInputElement>("page-h");

function apply(note: NoteDoc, p: Page | null): void {
  note.page = p;
  panel.hidden = true;
  fitView();
  const out = outsideCount();
  if (out) toast(`${out} item${out === 1 ? " is" : "s are"} outside the page`);
}

export function initPage(current: () => NoteDoc | null): void {
  $("fit").addEventListener("click", () => fitView());
  $("page-button").addEventListener("click", () => {
    panel.hidden = !panel.hidden;
    const p = current()?.page;
    wIn.value = String(p?.w ?? 1920);
    hIn.value = String(p?.h ?? 1080);
  });
  panel.addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-page]");
    const note = current();
    if (!b || !note) return;
    const [w, h] = (b.dataset.page ?? "").split("x").map(Number);
    apply(note, w && h ? { w, h } : null);
  });
  $("page-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const note = current();
    if (note) apply(note, { w: wIn.valueAsNumber, h: hIn.valueAsNumber });
  });
  // Close on a press anywhere else.
  document.addEventListener(
    "pointerdown",
    (e) => {
      const t = e.target as HTMLElement;
      if (!panel.hidden && !t.closest("#page-panel, #page-button")) panel.hidden = true;
    },
    true,
  );
}
