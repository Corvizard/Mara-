// The bar for selecting by touch (plan 0031): Copy, Duplicate, Delete and Done while
// selecting, then Paste until it's used or dismissed, also in another note. Mouse and
// keyboard users have shortcuts and never see it.
import { deleteSelected, onSelecting, stopSelecting } from "./canvas";
import { copySelection, duplicateSelection, pasteCopy } from "./clipboard";
import { $ } from "./dom";

const bar = $("select-bar");
let count = 0;
let canPaste = false;

function show(): void {
  bar.hidden = !count && !canPaste;
  bar.classList.toggle("selecting", count > 0);
  $("select-count").textContent = `${count} selected`;
}

export function initSelectBar(): void {
  onSelecting((n) => {
    count = n;
    show();
  });
  // Pressing a button must not take focus or end the selection first.
  bar.addEventListener("pointerdown", (e) => e.preventDefault());
  const on = (id: string, run: () => void): void =>
    $(id).addEventListener("click", () => {
      run();
      show();
    });
  on("select-copy", () => {
    canPaste = copySelection();
    stopSelecting();
  });
  on("select-duplicate", () => void duplicateSelection());
  on("select-delete", deleteSelected);
  on("select-done", () => {
    canPaste = false;
    stopSelecting();
  });
  on("select-paste", () => {
    canPaste = false;
    pasteCopy();
  });
}
