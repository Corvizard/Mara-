// The text controls in the bottom bar (plan 0012). With only text boxes selected, the
// ink controls give way to font, size, bold/italic/underline and alignment, and the
// swatches colour the text. Controls show the first selected box's style; a change
// applies to every selected box as one undo step.
import { onSelectionChange, selectedTexts, styleSelection } from "./canvas";
import { $ } from "./dom";
import { BUNDLED, DEFAULT_SIZE, MAX_SIZE, MIN_SIZE, styleOf, type TextStyle } from "./textstyle";

const bar = $("tools");
const fontSel = $<HTMLSelectElement>("font");
const preset = $<HTMLSelectElement>("size-preset");
const sizeIn = $<HTMLInputElement>("size");

/** True while the bar shows text controls. */
export const textMode = (): boolean => bar.classList.contains("text-mode");

/** The text box being typed in, if any: a change hands focus back to it. */
let editing: HTMLTextAreaElement | null = null;

function rememberEditing(): void {
  const a = document.activeElement;
  if (a instanceof HTMLTextAreaElement && a.closest(".item")) editing = a;
}

function apply(change: TextStyle): void {
  styleSelection(change);
  if (editing?.isConnected) editing.focus();
  editing = null;
}

function fontOptions(current: string | undefined): void {
  const opts: [string, string][] = Object.entries(BUNDLED).map(([id, f]) => [id, f.label]);
  if (current?.startsWith("sys:")) opts.push([current, current.slice(4)]);
  const want = opts.map(([v, l]) => `${v}\u0000${l}`).join("\u0001");
  if (fontSel.dataset.opts !== want) {
    fontSel.replaceChildren(
      ...opts.map(([v, l]) => {
        const o = document.createElement("option");
        o.value = v;
        o.textContent = l;
        return o;
      }),
    );
    fontSel.dataset.opts = want;
  }
  fontSel.value = current ?? "sans";
}

/** Show the selection's style, or switch back to ink controls. */
function refresh(): void {
  const list = selectedTexts();
  bar.classList.toggle("text-mode", !!list);
  if (!list) return;
  const s = styleOf(list[0]);
  fontOptions(s.font);
  const size = s.size ?? DEFAULT_SIZE;
  preset.value = [...preset.options].some((o) => o.value === String(size)) ? String(size) : "";
  if (document.activeElement !== sizeIn) sizeIn.value = String(size);
  for (const k of ["b", "i", "u"] as const) {
    bar.querySelector(`[data-style="${k}"]`)!.classList.toggle("active", !!s[k]);
  }
  for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-align]")) {
    b.classList.toggle("active", b.dataset.align === (s.align ?? "left"));
  }
  for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-color]")) {
    b.classList.toggle("active", b.dataset.color === (s.color ?? "fg"));
  }
}

/** Ctrl+B / I / U: toggle on every selected box, following the first one. */
export function toggleStyle(k: "b" | "i" | "u"): boolean {
  const list = selectedTexts();
  if (!list) return false;
  rememberEditing();
  apply({ [k]: !list[0].get(k) });
  return true;
}

export function initTextBar(): void {
  onSelectionChange(refresh);
  // Buttons don't take focus, so typing in a box carries on after a click.
  bar.addEventListener("pointerdown", (e) => {
    rememberEditing();
    if ((e.target as Element).closest("#text-tools button, .swatch")) e.preventDefault();
  });
  bar.addEventListener("click", (e) => {
    const sw = (e.target as Element).closest<HTMLButtonElement>(".swatch");
    if (sw?.dataset.color && textMode()) apply({ color: sw.dataset.color });
    const b = (e.target as Element).closest<HTMLButtonElement>("#text-tools button");
    if (!b) return;
    if (b.dataset.style) toggleStyle(b.dataset.style as "b" | "i" | "u");
    if (b.dataset.align) apply({ align: b.dataset.align as TextStyle["align"] });
  });
  fontSel.addEventListener("change", () => apply({ font: fontSel.value }));
  preset.addEventListener("change", () => {
    if (preset.value) apply({ size: Number(preset.value) });
  });
  const commitSize = (): void => {
    const n = Math.round(Number(sizeIn.value));
    if (!Number.isFinite(n) || sizeIn.value === "") return refresh();
    apply({ size: Math.min(MAX_SIZE, Math.max(MIN_SIZE, n)) });
  };
  sizeIn.addEventListener("change", commitSize);
  sizeIn.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      commitSize();
    }
    if (e.key === "Escape") {
      refresh();
      sizeIn.blur();
    }
    e.stopPropagation(); // digits and arrows are for the field, not canvas shortcuts
  });
}
