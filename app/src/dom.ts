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
  return el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement;
};
