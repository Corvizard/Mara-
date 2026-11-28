// The note list: search, folders (ADR 0014), open, create, move, delete.
import { invoke } from "@tauri-apps/api/core";
import type { NoteDoc } from "./doc";
import { $, toast } from "./dom";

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
  [notes, folders] = await Promise.all([listNotes(), invoke<string[]>("list_folders")]);
  render();
  return notes;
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
    el("button", { type: "button", className: "move", title: "Move to…", textContent: "⇄" }),
    el("button", { type: "button", className: "delete", title: "Delete note", textContent: "×" }),
  );
  li.dataset.id = n.id;
  li.dataset.parent = n.folder;
  li.classList.toggle("in-folder", n.folder !== "");
  li.classList.toggle("active", n.id === activeId);
  return li;
}

function folderRow(name: string, count: number, open: boolean): HTMLLIElement {
  const li = el(
    "li",
    { className: "folder" },
    el("span", { className: "twisty", textContent: open ? "▾" : "▸" }),
    el("span", { className: "name", textContent: name, title: "Double-click to rename" }),
    el("span", { className: "count", textContent: String(count) }),
    el("button", { type: "button", className: "add", title: `New note in ${name}`, textContent: "+" }),
    el("button", { type: "button", className: "delete", title: "Delete folder (its notes move out)", textContent: "×" }),
  );
  li.dataset.folder = name;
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

/** "Move to…": a small menu under the note's row (works on touch screens too). */
function showMoveMenu(row: HTMLLIElement, id: string): void {
  closeMoveMenu();
  const note = notes.find((n) => n.id === id);
  const choice = (text: string, folder: string) => {
    const b = el("button", { type: "button", textContent: text, disabled: note?.folder === folder });
    b.addEventListener("click", () => {
      closeMoveMenu();
      void moveNote(id, folder);
    });
    return b;
  };
  const menu = el(
    "li",
    { className: "move-menu" },
    choice("Top level", ""),
    ...folders.map((f) => choice(f, f)),
  );
  row.after(menu);
}

function closeMoveMenu(): void {
  list.querySelector(".move-menu")?.remove();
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
    if (!li || li.classList.contains("editing") || li.classList.contains("move-menu")) return;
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
    if (target.classList.contains("move")) {
      if (li.nextElementSibling?.classList.contains("move-menu")) closeMoveMenu();
      else showMoveMenu(li as HTMLLIElement, id);
      return;
    }
    closeMoveMenu();
    hooks.open(id);
  });

  list.addEventListener("dblclick", (e) => {
    const name = (e.target as HTMLElement).closest(".folder .name");
    const row = name?.closest<HTMLLIElement>("li.folder");
    if (row?.dataset.folder !== undefined) void renameFolder(row, row.dataset.folder);
  });

  // Drag a note onto a folder row to move it there, or onto any top-level spot (a top-level
  // note or the empty list area) to move it out.
  list.addEventListener("dragstart", (e) => {
    const id = (e.target as HTMLElement).closest<HTMLLIElement>("li.note")?.dataset.id;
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
    const folder = dropFolder(e);
    if (folder === null) return;
    e.preventDefault();
    for (const f of list.querySelectorAll(".drop-target")) f.classList.remove("drop-target");
    const row = folder ? list.querySelector(`li.folder[data-folder="${CSS.escape(folder)}"]`) : list;
    row?.classList.add("drop-target");
  });
  list.addEventListener("dragleave", () => {
    for (const f of list.querySelectorAll(".drop-target")) f.classList.remove("drop-target");
    list.classList.remove("drop-target");
  });
  list.addEventListener("drop", (e) => {
    const folder = dropFolder(e);
    const id = e.dataTransfer?.getData("application/x-mara-note");
    for (const f of list.querySelectorAll(".drop-target")) f.classList.remove("drop-target");
    list.classList.remove("drop-target");
    if (folder === null || !id) return;
    e.preventDefault();
    if (notes.find((n) => n.id === id)?.folder !== folder) void moveNote(id, folder);
  });

  $("new-note").addEventListener("click", async () => {
    const id = await createNote();
    await refreshSidebar();
    hooks.open(id);
  });
  $("new-folder").addEventListener("click", () => void newFolder());
  $("toggle-sidebar").addEventListener("click", () => document.body.classList.toggle("no-sidebar"));
}
