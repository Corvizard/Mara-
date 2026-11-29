// The text controls in the bottom bar (plan 0012). With only text boxes selected, the
// ink controls give way to font, size, bold/italic/underline and alignment, and the
// swatches colour the text. Controls show the first selected box's style; a change
// applies to every selected box as one undo step.
import { invoke } from "@tauri-apps/api/core";
import { onSelectionChange, selectedTexts, styleSelection } from "./canvas";
import { $ } from "./dom";
import { BUNDLED, DEFAULT_SIZE, MAX_SIZE, MIN_SIZE, styleOf, type TextStyle } from "./textstyle";

const bar = $("tools");
const fontSel = $<HTMLSelectElement>("font");
const preset = $<HTMLSelectElement>("size-preset");
const sizeIn = $<HTMLInputElement>("size");
const panel = $("font-panel");
const search = $<HTMLInputElement>("font-search");
const fontList = $("font-list");
const MORE = "\u0000more";

/** Android WebView renders system fonts only under generic names (`cursive`,
 *  `serif`...), not their own family names, so installed fonts can't be offered there
 *  (checked on the emulator, ADR 0015). */
const INSTALLED_FONTS = !/Android/i.test(navigator.userAgent);

/** Installed font families (Rust `list_fonts`), fetched once when first needed. */
let installed: string[] | null = null;
let loading: Promise<void> | null = null;

function loadInstalled(): Promise<void> {
  loading ??= (INSTALLED_FONTS ? invoke<string[]>("list_fonts") : Promise.resolve([]))
    .catch(() => [])
    .then((names) => {
      installed = names;
      refresh();
    });
  return loading;
}

/** True while the bar shows text controls. */
export const textMode = (): boolean => bar.classList.contains("text-mode");

/* One alignment button (room in the toolbar, plan 0015): it shows the current alignment
   and a click moves to the next. Icon lines: [x, length] at y = 4, 8, 12. */
type Align = NonNullable<TextStyle["align"]>;
const NEXT_ALIGN: Record<Align, Align> = { left: "center", center: "right", right: "left" };
const ALIGN_NAME: Record<Align, string> = { left: "left", center: "centre", right: "right" };
const ALIGN_LINES: Record<Align, [number, number][]> = {
  left: [[2, 12], [2, 8], [2, 10]],
  center: [[2, 12], [4, 8], [3, 10]],
  right: [[2, 12], [6, 8], [4, 10]],
};

function showAlign(a: Align): void {
  const b = $<HTMLButtonElement>("align");
  if (b.dataset.align === a && b.dataset.drawn) return;
  b.dataset.align = a;
  b.dataset.drawn = "1";
  b.title = `Alignment: ${ALIGN_NAME[a]} (click for ${ALIGN_NAME[NEXT_ALIGN[a]]})`;
  const paths = b.querySelectorAll("path");
  ALIGN_LINES[a].forEach(([x, len], i) => paths[i].setAttribute("d", `M${x} ${4 + 4 * i}h${len}`));
}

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
  if (current?.startsWith("sys:")) {
    const name = current.slice(4);
    if (!installed) void loadInstalled();
    const missing = installed && !installed.includes(name);
    opts.push([current, missing ? `${name} (not on this device)` : name]);
  }
  if (INSTALLED_FONTS) opts.push([MORE, "More fonts…"]);
  const want = opts.map(([v, l]) => `${v}\u0000${l}`).join("\u0001");
  if (fontSel.dataset.opts !== want) {
    fontSel.replaceChildren(
      ...opts.map(([v, l]) => {
        const o = document.createElement("option");
        o.value = v;
        o.textContent = l;
        if (BUNDLED[v]) o.style.fontFamily = BUNDLED[v].family;
        return o;
      }),
    );
    fontSel.dataset.opts = want;
  }
  fontSel.value = current ?? "sans";
}

/* ------------------------------------------------- installed-font picker --- */

function showMatches(): void {
  const q = search.value.trim().toLowerCase();
  const names = (installed ?? []).filter((n) => n.toLowerCase().includes(q)).slice(0, 200);
  fontList.replaceChildren(
    ...names.map((n, k) => {
      const li = document.createElement("li");
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = n;
      b.dataset.family = n;
      b.classList.toggle("active", k === 0);
      li.append(b);
      return li;
    }),
  );
  if (!names.length) {
    const li = document.createElement("li");
    li.className = "empty";
    li.textContent = installed ? "No matching fonts" : "Loading…";
    fontList.append(li);
  }
}

async function openPicker(): Promise<void> {
  panel.hidden = false;
  search.value = "";
  showMatches();
  search.focus();
  await loadInstalled();
  if (!panel.hidden) showMatches();
}

function closePicker(): void {
  if (panel.hidden) return;
  panel.hidden = true;
  if (editing?.isConnected) editing.focus();
}

function pick(family: string): void {
  panel.hidden = true;
  apply({ font: `sys:${family}` });
}

/** Show the selection's style, or switch back to ink controls. */
function refresh(): void {
  const list = selectedTexts();
  bar.classList.toggle("text-mode", !!list);
  if (!list) {
    panel.hidden = true;
    return;
  }
  const s = styleOf(list[0]);
  fontOptions(s.font);
  const size = s.size ?? DEFAULT_SIZE;
  preset.value = [...preset.options].some((o) => o.value === String(size)) ? String(size) : "";
  if (document.activeElement !== sizeIn) sizeIn.value = String(size);
  for (const k of ["b", "i", "u"] as const) {
    bar.querySelector(`[data-style="${k}"]`)!.classList.toggle("active", !!s[k]);
  }
  showAlign(s.align ?? "left");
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
  // A text control or the picker taking focus from the box being typed in.
  document.addEventListener("focusout", (e) => {
    const t = e.target;
    const to = e.relatedTarget as Element | null;
    if (t instanceof HTMLTextAreaElement && t.closest(".item") && to?.closest("#text-tools, #font-panel, #color-panel")) editing = t;
  });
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
    if (b.dataset.align) apply({ align: NEXT_ALIGN[b.dataset.align as Align] });
  });
  fontSel.addEventListener("change", () => {
    if (fontSel.value !== MORE) return apply({ font: fontSel.value });
    refresh(); // back to the current font while the picker is open
    void openPicker();
  });
  search.addEventListener("input", showMatches);
  search.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Escape") closePicker();
    if (e.key === "Enter") {
      e.preventDefault(); // or the Enter lands in the box that gets focus back
      const first = fontList.querySelector<HTMLButtonElement>("button[data-family]");
      if (first) pick(first.dataset.family!);
    }
  });
  fontList.addEventListener("pointerdown", (e) => e.preventDefault()); // keep focus for pick()
  fontList.addEventListener("click", (e) => {
    const b = (e.target as Element).closest<HTMLButtonElement>("button[data-family]");
    if (b) pick(b.dataset.family!);
  });
  document.addEventListener("pointerdown", (e) => {
    if (!panel.hidden && !(e.target as Element).closest("#font-panel, #font")) panel.hidden = true;
  });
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
