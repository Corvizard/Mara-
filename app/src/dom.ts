/** Look up an element that index.html guarantees exists. */
export function $<T extends HTMLElement | SVGElement = HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) throw new Error(`missing #${id}`);
  return el as unknown as T;
}

export const uid = (): string => crypto.randomUUID().replaceAll("-", "").slice(0, 12);

/** Phone-sized screens (the note list becomes an overlay; see styles.css). */
export const narrow = (): boolean => window.matchMedia("(max-width: 700px)").matches;

/** True while the user is typing in a text field (so shortcuts stay out of the way). */
export const isTyping = (): boolean => {
  const el = document.activeElement;
  return el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement || (el instanceof HTMLElement && el.isContentEditable);
};

let toastTimer = 0;
/** A short message at the bottom of the canvas (errors the user should see). */
export function toast(message: string): void {
  const t = $("toast");
  t.textContent = message;
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => t.classList.remove("show"), 4000);
}

/** Close a popover on a press outside it and outside `keep` (a selector: its own button),
 *  or on Escape. One rule for every popover, so they all behave alike. */
export function dismissable(panel: HTMLElement, keep: string, close: () => void): void {
  document.addEventListener(
    "pointerdown",
    (e) => {
      if (!panel.hidden && !(e.target as Element).closest(keep)) close();
    },
    true,
  );
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !panel.hidden) close();
  });
}
