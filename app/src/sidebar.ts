// The note list: search, folders (ADR 0014), open, create, move, delete.
import { invoke } from "@tauri-apps/api/core";
import type { NoteDoc } from "./doc";
import { openColorPanel } from "./colorpanel";
import { $, toast } from "./dom";
import {
  folderColor,
  folderSort,
  noteSort,
  placeFolder,
  placeNote,
  renameFolderLook,
  setFolderColor,
  setFolderSort,
  setNoteSort,
  sortFolders,
  sortNotes,
  type Sort,
} from "./folders";

export interface NoteSummary {
  id: string;
  title: string;
  folder: string;
  /** Last edit, Unix milliseconds. */
  edited: number;
}

interface Hooks {
  open: (id: string) => void;
  afterDelete: (id: string) => void;
  /** The open note: it is moved through its document, not by Rust. */
  current: () => NoteDoc | null;
}

const list = $("notes");
const search = $<HTMLInputElement>("search");
const COLLAPSED = "mara.collapsedFolders";
let hooks: Hooks = { open: () => {}, afterDelete: () => {}, current: () => null };
let activeId: string | null = null;
/** Both in the order shown (notes: within each folder). */
let notes: NoteSummary[] = [];
let folders: string[] = [];
let collapsed = new Set<string>(loadCollapsed());

function loadCollapsed(): string[] {
  try {
    return JSON.parse(localStorage.getItem(COLLAPSED) ?? "[]") as string[];
  } catch {
    return [];
  }
}

function saveCollapsed(): void {
  try {
    localStorage.setItem(COLLAPSED, JSON.stringify([...collapsed]));
  } catch {
    /* storage unavailable: collapse state just isn't remembered */
  }
}

export async function listNotes(): Promise<NoteSummary[]> {
  return invoke<NoteSummary[]>("list_notes");
}

export async function createNote(folder = ""): Promise<string> {
  return invoke<string>("create_note", { title: "", folder });
}

/** Reload notes and folders from Rust and redraw. Returns the notes, last edited first. */
export async function refreshSidebar(): Promise<NoteSummary[]> {
  const [loaded, names] = await Promise.all([listNotes(), invoke<string[]>("list_folders")]);
  notes = loaded;
  folders = names;
  arrange();
  return loaded;
}

/** Sort notes and folders as chosen and redraw. */
function arrange(): void {
  notes = sortNotes(notes);
  // An empty folder has no edit to sort by: it goes last.
  folders = sortFolders(folders, (f) => notes.reduce((t, n) => (n.folder === f ? Math.max(t, n.edited) : t), 0));
  render();
}

const noteIds = (): string[] => notes.map((n) => n.id);

/** The open note was just edited: move it (and its folder) to where the order now puts it.
 *  Never under an open menu, a name being typed or a drag; the next edit catches up. */
export function noteEdited(id: string): void {
  const n = notes.find((x) => x.id === id);
  if (!n) return;
  n.edited = Date.now();
  if (list.querySelector(".row-menu, .editing, .armed, .dragging")) return;
  const at = (all: NoteSummary[]): string => all.map((x) => x.id).join();
  const foldersMove = n.folder !== "" && folderSort() === "edited" && folders[0] !== n.folder;
  if (foldersMove || at(sortNotes(notes)) !== at(notes)) arrange();
}

const label = (n: NoteSummary): string => n.title || "Untitled";

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
}

function noteRow(n: NoteSummary): HTMLLIElement {
  const li = el(
    "li",
    { className: "note", draggable: true },
    el("span", { className: "name", textContent: label(n) }),
    el("button", { type: "button", className: "menu", title: "Duplicate, order, move…", ariaLabel: "Note menu", textContent: "⋯" }),
    el("button", { type: "button", className: "delete", title: "Delete note", textContent: "×" }),
  );
  li.dataset.id = n.id;
  li.dataset.parent = n.folder;
  li.classList.toggle("in-folder", n.folder !== "");
  li.classList.toggle("active", n.id === activeId);
  tint(li, n.folder);
  return li;
}

/** Colour-coded folders: the folder's row and its notes carry its colour (styles.css). */
function tint(li: HTMLLIElement, folder: string): void {
  const color = folderColor(folder);
  li.classList.toggle("tinted", !!color);
  if (color) li.style.setProperty("--folder", color);
}

function folderRow(name: string, count: number, open: boolean): HTMLLIElement {
  const li = el(
    "li",
    { className: "folder", draggable: true },
    el("span", { className: "twisty", textContent: open ? "▾" : "▸" }),
    el("span", { className: "name", textContent: name, title: "Double-click to rename" }),
    el("span", { className: "count", textContent: String(count) }),
    el("button", { type: "button", className: "add", title: `New note in ${name}`, textContent: "+" }),
    el("button", { type: "button", className: "menu", title: "Colour, order…", ariaLabel: "Folder menu", textContent: "⋯" }),
    el("button", { type: "button", className: "delete", title: "Delete folder (its notes move out)", textContent: "×" }),
  );
  li.dataset.folder = name;
  tint(li, name);
  return li;
}

/** Draw folders (with their notes) and then top-level notes. While searching, matching
 *  notes show in every folder whatever its collapse state. */
function render(): void {
  const q = search.value.trim().toLowerCase();
  const hit = (n: NoteSummary) => !q || label(n).toLowerCase().includes(q) || n.folder.toLowerCase().includes(q);
  const rows: HTMLLIElement[] = [];
  for (const f of folders) {
    const inside = notes.filter((n) => n.folder === f);
    const shown = inside.filter(hit);
    if (q && !shown.length && !f.toLowerCase().includes(q)) continue;
    const open = q !== "" || !collapsed.has(f);
    rows.push(folderRow(f, inside.length, open));
    for (const n of shown) {
      const row = noteRow(n);
      row.hidden = !open;
      rows.push(row);
    }
  }
  rows.push(...notes.filter((n) => n.folder === "" && hit(n)).map(noteRow));
  if (q && !rows.length) rows.push(el("li", { className: "empty", textContent: "No matching notes" }));
  list.replaceChildren(...rows);
}

/** Update one entry's label without a round trip (while the title is being typed). */
export function setSidebarTitle(id: string, title: string): void {
  const n = notes.find((x) => x.id === id);
  if (n) n.title = title;
  const name = list.querySelector(`li[data-id="${id}"] .name`);
  if (name) name.textContent = title || "Untitled";
}

export function setActive(id: string): void {
  activeId = id;
  for (const li of list.querySelectorAll<HTMLLIElement>("li.note")) {
    li.classList.toggle("active", li.dataset.id === id);
  }
}

/** Collapse or expand a folder in place. Not redrawing keeps the row under the pointer,
 *  so a double-click (rename) still reaches it. */
function toggleFolder(row: HTMLLIElement, folder: string): void {
  const open = collapsed.has(folder);
  if (open) collapsed.delete(folder);
  else collapsed.add(folder);
  saveCollapsed();
  if (search.value.trim()) return; // while searching, every folder stays open
  row.querySelector(".twisty")!.textContent = open ? "▾" : "▸";
  for (const li of list.querySelectorAll<HTMLLIElement>(`li.note[data-parent="${CSS.escape(folder)}"]`)) {
    li.hidden = !open;
  }
}

/** Move a note to `folder` ("" = top level). */
export async function moveNote(id: string, folder: string): Promise<void> {
  const cur = hooks.current();
  try {
    if (cur?.id === id) {
      cur.folder = folder;
      await cur.flushed(); // Rust must have the change before the list is reloaded
    } else await invoke("move_note", { id, folder });
  } catch (e) {
    toast(`Couldn't move the note: ${e}`);
  }
  collapsed.delete(folder); // show where it went
  saveCollapsed();
  await refreshSidebar();
}

/** Two-step delete: the first click arms the button, a second within 3 s confirms. */
function armed(button: HTMLElement): boolean {
  if (button.classList.contains("armed")) return true;
  const text = button.textContent;
  button.classList.add("armed");
  button.textContent = "Delete?";
  setTimeout(() => {
    button.classList.remove("armed");
    button.textContent = text;
  }, 3000);
  return false;
}

/** An inline text field in the list (new folder, rename). Resolves with the text, or null
 *  on Escape or an empty value. */
function askName(anchor: HTMLLIElement | null, initial: string): Promise<string | null> {
  return new Promise((resolve) => {
    const input = el("input", { className: "folder-name", value: initial, placeholder: "Folder name", maxLength: 64 });
    const row = el("li", { className: "folder editing" }, input);
    if (anchor) anchor.replaceWith(row);
    else list.prepend(row);
    let done = false;
    const finish = (value: string | null) => {
      if (done) return;
      done = true;
      resolve(value?.trim() ? value.trim() : null);
    };
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") finish(input.value);
      if (e.key === "Escape") finish(null);
      e.stopPropagation(); // keep canvas shortcuts out of the way
    });
    input.addEventListener("blur", () => finish(input.value));
    input.focus();
    input.select();
  });
}

async function newFolder(): Promise<void> {
  const name = await askName(null, "");
  if (name) {
    try {
      await invoke("create_folder", { name });
    } catch (e) {
      toast(String(e));
    }
  }
  await refreshSidebar();
}

async function renameFolder(row: HTMLLIElement, from: string): Promise<void> {
  const to = await askName(row, from);
  if (to && to !== from) {
    try {
      const name = await invoke<string>("rename_folder", { from, to });
      const cur = hooks.current();
      if (cur?.folder === from) {
        cur.folder = name;
        await cur.flushed();
      }
      renameFolderLook(from, name);
      if (collapsed.delete(from)) collapsed.add(name);
      saveCollapsed();
    } catch (e) {
      toast(String(e));
    }
  }
  await refreshSidebar();
}

async function deleteFolder(name: string): Promise<void> {
  try {
    await invoke("delete_folder", { name });
    renameFolderLook(name, null);
    const cur = hooks.current();
    if (cur?.folder === name) {
      cur.folder = "";
      await cur.flushed();
    }
  } catch (e) {
    toast(String(e));
  }
  await refreshSidebar();
}

/** A small menu under a row of the list (works on touch screens too). `owner` names the
 *  row, so its button closes the menu it opened. */
function openMenu(row: HTMLLIElement | null, owner: string, ...content: Node[]): void {
  closeMenu();
  const menu = el("li", { className: "row-menu" }, ...content);
  menu.dataset.owner = owner;
  if (row) row.after(menu);
  else list.prepend(menu);
}

function closeMenu(): void {
  list.querySelector(".row-menu")?.remove();
}

const isMenuOpen = (owner: string): boolean => list.querySelector<HTMLElement>(".row-menu")?.dataset.owner === owner;

function choice(text: string, run: () => void, disabled = false): HTMLButtonElement {
  const b = el("button", { type: "button", textContent: text, disabled });
  b.addEventListener("click", () => {
    closeMenu();
    run();
  });
  return b;
}

const heading = (text: string): HTMLElement => el("span", { className: "menu-label", textContent: text });

async function duplicateNote(note: NoteSummary): Promise<void> {
  try {
    const cur = hooks.current();
    if (cur?.id === note.id) await cur.flushed(); // Rust copies what it has saved
    const id = await invoke<string>("duplicate_note", { id: note.id, title: `${label(note)} copy` });
    await refreshSidebar();
    hooks.open(id);
  } catch (e) {
    toast(`Couldn't duplicate the note: ${e}`);
  }
}

function showNoteMenu(row: HTMLLIElement, id: string): void {
  const note = notes.find((n) => n.id === id);
  if (!note) return;
  const to = (text: string, folder: string) => choice(text, () => void moveNote(id, folder), note.folder === folder);
  const group = notes.filter((n) => n.folder === note.folder);
  const at = group.indexOf(note);
  // The menu stays open, so a note can be moved several places without reopening it.
  const move = (before: string | null): void => {
    placeNote(id, before, noteIds());
    arrange();
    const moved = list.querySelector<HTMLLIElement>(`li.note[data-id="${id}"]`);
    if (!moved) return;
    showNoteMenu(moved, id);
    moved.scrollIntoView({ block: "nearest" });
  };
  openMenu(
    row,
    id,
    choice("Duplicate", () => void duplicateNote(note)),
    choice("Move up", () => move(group[at - 1].id), at <= 0),
    choice("Move down", () => move(group[at + 2]?.id ?? null), at === group.length - 1),
    heading("Move to"),
    to("Top level", ""),
    ...folders.map((f) => to(f, f)),
  );
}

const FOLDER_COLORS = ["#e5484d", "#f76b15", "#e2a336", "#30a46c", "#12a594", "#3e63dd", "#8e4ec6", "#d6409f"];

function showFolderMenu(row: HTMLLIElement, name: string): void {
  const paint = (color: string | null): void => {
    setFolderColor(name, color);
    render();
  };
  const swatch = (color: string): HTMLButtonElement => {
    const b = choice("", () => paint(color));
    b.className = "swatch";
    b.title = color;
    b.style.background = color;
    b.classList.toggle("active", folderColor(name) === color);
    return b;
  };
  const custom = el("button", { type: "button", className: "swatch custom", title: "Custom colour" });
  custom.addEventListener("click", () =>
    openColorPanel(custom, folderColor(name) ?? FOLDER_COLORS[5], (c) => {
      closeMenu();
      paint(c);
    }),
  );
  const at = folders.indexOf(name);
  const move = (before: string | null): void => {
    placeFolder(name, before, folders);
    arrange();
  };
  openMenu(
    row,
    `folder:${name}`,
    heading("Colour"),
    ...FOLDER_COLORS.map(swatch),
    custom,
    choice("None", () => paint(null), !folderColor(name)),
    heading("Folder"),
    choice("Move up", () => move(folders[at - 1]), at <= 0),
    choice("Move down", () => move(folders[at + 2] ?? null), at === folders.length - 1),
    choice("Rename", () => void renameFolder(row, name)),
  );
}

function showSortMenu(): void {
  const by = (now: Sort, set: (sort: Sort) => void): HTMLButtonElement[] =>
    (
      [
        ["Last edited", "edited"],
        ["Name", "name"],
        ["My order", "manual"],
      ] as const
    ).map(([text, sort]) => {
      const b = choice(text, () => {
        set(sort);
        void refreshSidebar();
      });
      b.classList.toggle("active", now === sort);
      return b;
    });
  openMenu(
    null,
    "sort",
    heading("Notes"),
    ...by(noteSort(), (sort) => setNoteSort(sort, noteIds())),
    heading("Folders"),
    ...by(folderSort(), (sort) => setFolderSort(sort, folders)),
    heading("My order: drag them, or use Move up and Move down in their ⋯ menu."),
  );
}

export function initSidebar(h: Hooks): void {
  hooks = h;
  search.addEventListener("input", render);
  search.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      search.value = "";
      render();
      search.blur();
    }
  });

  list.addEventListener("click", async (e) => {
    const target = e.target as HTMLElement;
    const li = target.closest("li");
    if (!li || li.classList.contains("editing") || li.classList.contains("row-menu")) return;
    const folder = li.dataset.folder;
    if (folder !== undefined) {
      if (target.classList.contains("delete")) {
        if (armed(target)) await deleteFolder(folder);
        return;
      }
      if (target.classList.contains("add")) {
        const id = await createNote(folder);
        collapsed.delete(folder);
        saveCollapsed();
        await refreshSidebar();
        hooks.open(id);
        return;
      }
      if (target.classList.contains("menu")) {
        if (isMenuOpen(`folder:${folder}`)) closeMenu();
        else showFolderMenu(li as HTMLLIElement, folder);
        return;
      }
      toggleFolder(li as HTMLLIElement, folder);
      return;
    }
    const id = li.dataset.id;
    if (!id) return;
    if (target.classList.contains("delete")) {
      if (!armed(target)) return;
      await invoke("delete_note", { id });
      hooks.afterDelete(id);
      return;
    }
    if (target.classList.contains("menu")) {
      if (isMenuOpen(id)) closeMenu();
      else showNoteMenu(li as HTMLLIElement, id);
      return;
    }
    closeMenu();
    hooks.open(id);
  });

  // Right-click, or a long press on touch screens, opens the row's menu.
  list.addEventListener("contextmenu", (e) => {
    const li = (e.target as HTMLElement).closest<HTMLLIElement>("li.note, li.folder:not(.editing)");
    if (!li) return;
    e.preventDefault();
    if (li.dataset.folder !== undefined) showFolderMenu(li, li.dataset.folder);
    else if (li.dataset.id) showNoteMenu(li, li.dataset.id);
  });

  list.addEventListener("dblclick", (e) => {
    const name = (e.target as HTMLElement).closest(".folder .name");
    const row = name?.closest<HTMLLIElement>("li.folder");
    if (row?.dataset.folder !== undefined) void renameFolder(row, row.dataset.folder);
  });

  // Drag a folder to reorder: it lands before the folder under the pointer, or after it
  // from its lower half. Over a folder's notes it lands after that folder.
  let draggedFolder: string | null = null;
  const dropPlace = (e: DragEvent): { mark: HTMLLIElement; before: string | null; after: boolean } | null => {
    if (draggedFolder === null) return null;
    let li = (e.target as HTMLElement).closest<HTMLLIElement>("li");
    let after = true;
    if (li?.dataset.folder !== undefined) {
      const r = li.getBoundingClientRect();
      after = e.clientY > r.top + r.height / 2;
    } else {
      const name = li?.dataset.parent || folders[folders.length - 1];
      li = list.querySelector<HTMLLIElement>(`li.folder[data-folder="${CSS.escape(name)}"]`);
    }
    if (!li) return null;
    const name = li.dataset.folder!;
    return { mark: li, before: after ? (folders[folders.indexOf(name) + 1] ?? null) : name, after };
  };
  // Drag a note within its folder to reorder it. Over a note in another folder it moves
  // there, and with "My order" also to that place; other orders decide the place themselves.
  let draggedNote: string | null = null;
  const notePlace = (e: DragEvent): { mark: HTMLLIElement; before: string | null; after: boolean } | null => {
    const mark = (e.target as HTMLElement).closest<HTMLLIElement>("li.note");
    const over = notes.find((n) => n.id === mark?.dataset.id);
    const dragged = notes.find((n) => n.id === draggedNote);
    if (!mark || !over || !dragged || over === dragged) return null;
    if (over.folder !== dragged.folder && noteSort() !== "manual") return null;
    const r = mark.getBoundingClientRect();
    const after = e.clientY > r.top + r.height / 2;
    const group = notes.filter((n) => n.folder === over.folder && n !== dragged);
    return { mark, before: after ? (group[group.indexOf(over) + 1]?.id ?? null) : over.id, after };
  };
  const clearMarks = (): void => {
    for (const f of list.querySelectorAll(".drop-target, .drop-before, .drop-after"))
      f.classList.remove("drop-target", "drop-before", "drop-after");
    list.classList.remove("drop-target");
  };
  list.addEventListener("dragend", () => {
    draggedFolder = draggedNote = null;
    list.querySelector(".dragging")?.classList.remove("dragging");
    clearMarks();
  });

  // Drag a note onto a folder row to move it there, or onto any top-level spot (a top-level
  // note or the empty list area) to move it out.
  list.addEventListener("dragstart", (e) => {
    const li = (e.target as HTMLElement).closest<HTMLLIElement>("li");
    const id = li?.dataset.id;
    draggedFolder = li?.dataset.folder ?? null;
    draggedNote = id ?? null;
    li?.classList.add("dragging");
    if (draggedFolder !== null && e.dataTransfer) {
      e.dataTransfer.setData("application/x-mara-folder", draggedFolder);
      e.dataTransfer.effectAllowed = "move";
    }
    if (id && e.dataTransfer) {
      e.dataTransfer.setData("application/x-mara-note", id);
      e.dataTransfer.effectAllowed = "move";
    }
  });
  const dropFolder = (e: DragEvent): string | null => {
    if (!e.dataTransfer?.types.includes("application/x-mara-note")) return null;
    const li = (e.target as HTMLElement).closest<HTMLLIElement>("li");
    if (li?.dataset.folder !== undefined) return li.dataset.folder;
    const id = li?.dataset.id;
    if (id) return notes.find((n) => n.id === id)?.folder ?? "";
    return "";
  };
  list.addEventListener("dragover", (e) => {
    const place = dropPlace(e) ?? notePlace(e);
    if (place) {
      e.preventDefault();
      clearMarks();
      place.mark.classList.add(place.after ? "drop-after" : "drop-before");
      return;
    }
    const folder = dropFolder(e);
    if (folder === null) return;
    e.preventDefault();
    clearMarks();
    const row = folder ? list.querySelector(`li.folder[data-folder="${CSS.escape(folder)}"]`) : list;
    row?.classList.add("drop-target");
  });
  list.addEventListener("dragleave", clearMarks);
  list.addEventListener("drop", (e) => {
    const place = dropPlace(e);
    if (place && draggedFolder !== null) {
      e.preventDefault();
      placeFolder(draggedFolder, place.before, folders);
      draggedFolder = null;
      arrange();
      return;
    }
    const spot = notePlace(e);
    const folder = dropFolder(e);
    const id = e.dataTransfer?.getData("application/x-mara-note");
    draggedNote = null; // redrawing removes the dragged row, so its dragend never gets here
    clearMarks();
    if (folder === null || !id) return;
    e.preventDefault();
    if (spot) placeNote(id, spot.before, noteIds());
    if (notes.find((n) => n.id === id)?.folder !== folder) void moveNote(id, folder);
    else if (spot) arrange();
  });

  $("new-note").addEventListener("click", async () => {
    const id = await createNote();
    await refreshSidebar();
    hooks.open(id);
  });
  $("new-folder").addEventListener("click", () => void newFolder());
  $("sort-folders").addEventListener("click", () => (isMenuOpen("sort") ? closeMenu() : showSortMenu()));
  $("toggle-sidebar").addEventListener("click", () => document.body.classList.toggle("no-sidebar"));
}
