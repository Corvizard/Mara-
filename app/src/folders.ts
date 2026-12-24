// How folders look on this device: their order and colours (plan 0031). Kept per device
// (user, 2026-12-24): syncing it would need the shared index note ADR 0014 avoids.

export type FolderSort = "edited" | "name" | "manual";

interface Look {
  sort: FolderSort;
  /** "My order". Folders not in it (new ones) come last. */
  order: string[];
  colors: Record<string, string>;
}

const KEY = "mara.folderLook";
const look: Look = { sort: "edited", order: [], colors: {} };

try {
  const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Look>;
  if (saved.sort === "name" || saved.sort === "manual") look.sort = saved.sort;
  if (Array.isArray(saved.order)) look.order = saved.order.filter((f) => typeof f === "string");
  for (const [f, c] of Object.entries(saved.colors ?? {})) if (/^#[0-9a-f]{6}$/.test(c)) look.colors[f] = c;
} catch {
  /* storage unavailable or damaged: start with the defaults */
}

function save(): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(look));
  } catch {
    /* storage unavailable: not remembered */
  }
}

export const folderSort = (): FolderSort => look.sort;
export const folderColor = (name: string): string | undefined => look.colors[name];

/** `names` (A–Z from Rust) in the chosen order. `edited` is a folder's latest edit. */
export function sortFolders(names: string[], edited: (name: string) => number): string[] {
  if (look.sort === "name") return names;
  const rank = (f: string): number => {
    if (look.sort === "edited") return -edited(f);
    const i = look.order.indexOf(f);
    return i < 0 ? look.order.length : i;
  };
  return [...names].sort((a, b) => rank(a) - rank(b)); // stable: ties stay A–Z
}

/** Choose how folders are sorted. "My order" starts from `shown`, the order on screen. */
export function setFolderSort(sort: FolderSort, shown: string[]): void {
  if (sort === "manual" && !look.order.length) look.order = [...shown];
  look.sort = sort;
  save();
}

/** Put `name` before `before` (null: last) in the order on screen, and keep that order. */
export function placeFolder(name: string, before: string | null, shown: string[]): void {
  if (name === before) return;
  const order = shown.filter((f) => f !== name);
  const at = before === null ? -1 : order.indexOf(before);
  order.splice(at < 0 ? order.length : at, 0, name);
  look.order = order;
  look.sort = "manual";
  save();
}

export function setFolderColor(name: string, color: string | null): void {
  if (color) look.colors[name] = color;
  else delete look.colors[name];
  save();
}

/** A renamed folder keeps its place and colour; a deleted one (`to` = null) is forgotten. */
export function renameFolderLook(from: string, to: string | null): void {
  const color = look.colors[from];
  delete look.colors[from];
  if (to && color) look.colors[to] ??= color;
  look.order = look.order.flatMap((f) => (f !== from ? [f] : to && !look.order.includes(to) ? [to] : []));
  save();
}
