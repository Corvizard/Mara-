// How the note list looks on this device: the order of folders and of notes, and folder
// colours (plan 0031). Kept per device (user, 2026-12-24): syncing it would need the shared index note ADR 0014 avoids.

/** How folders, or the notes in each folder, are ordered. */
export type Sort = "edited" | "name" | "manual";

interface Look {
  sort: Sort;
  /** "My order". Folders not in it (new ones) come last. */
  order: string[];
  colors: Record<string, string>;
  noteSort: Sort;
  /** Note IDs in "My order", all folders in one list. Notes not in it (new ones) come first. */
  noteOrder: string[];
}

const KEY = "mara.folderLook";
const look: Look = { sort: "edited", order: [], colors: {}, noteSort: "edited", noteOrder: [] };

try {
  const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Look>;
  if (saved.sort === "name" || saved.sort === "manual") look.sort = saved.sort;
  if (Array.isArray(saved.order)) look.order = saved.order.filter((f) => typeof f === "string");
  if (saved.noteSort === "name" || saved.noteSort === "manual") look.noteSort = saved.noteSort;
  if (Array.isArray(saved.noteOrder)) look.noteOrder = saved.noteOrder.filter((id) => typeof id === "string");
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

export const folderSort = (): Sort => look.sort;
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
export function setFolderSort(sort: Sort, shown: string[]): void {
  if (sort === "manual" && !look.order.length) look.order = [...shown];
  look.sort = sort;
  save();
}

/** `list` without `item`, with it put back before `before` (null: last). */
function placed(list: string[], item: string, before: string | null): string[] {
  const out = list.filter((x) => x !== item);
  const at = before === null ? -1 : out.indexOf(before);
  out.splice(at < 0 ? out.length : at, 0, item);
  return out;
}

/** Put `name` before `before` (null: last) in the order on screen, and keep that order. */
export function placeFolder(name: string, before: string | null, shown: string[]): void {
  if (name === before) return;
  look.order = placed(shown, name, before);
  look.sort = "manual";
  save();
}

export const noteSort = (): Sort => look.noteSort;

/** Notes in the chosen order. Only the order within a folder shows. */
export function sortNotes<T extends { id: string; title: string; edited: number }>(notes: T[]): T[] {
  const out = [...notes].sort((a, b) => b.edited - a.edited);
  if (look.noteSort === "name")
    out.sort((a, b) => (a.title || "Untitled").localeCompare(b.title || "Untitled", undefined, { numeric: true, sensitivity: "base" }));
  if (look.noteSort === "manual") {
    const rank = new Map(look.noteOrder.map((id, i) => [id, i]));
    out.sort((a, b) => (rank.get(a.id) ?? -1) - (rank.get(b.id) ?? -1));
  }
  return out;
}

/** Choose how notes are sorted. "My order" starts from `shown`, the order on screen. */
export function setNoteSort(sort: Sort, shown: string[]): void {
  if (sort === "manual" && !look.noteOrder.length) look.noteOrder = [...shown];
  look.noteSort = sort;
  save();
}

/** Put note `id` before `before` (null: last) in the order on screen, and keep that order. */
export function placeNote(id: string, before: string | null, shown: string[]): void {
  if (id === before) return;
  look.noteOrder = placed(shown, id, before);
  look.noteSort = "manual";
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
