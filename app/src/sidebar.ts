// The note list: open, create, delete.
import { invoke } from "@tauri-apps/api/core";
import { $ } from "./dom";

export interface NoteSummary {
  id: string;
  title: string;
}

const list = $("notes");
let onOpen: (id: string) => void = () => {};
let activeId: string | null = null;

export async function listNotes(): Promise<NoteSummary[]> {
  return invoke<NoteSummary[]>("list_notes");
}

export async function createNote(): Promise<string> {
  return invoke<string>("create_note", { title: "" });
}

export async function refreshSidebar(): Promise<NoteSummary[]> {
  const notes = await listNotes();
  list.replaceChildren(
    ...notes.map((n) => {
      const li = document.createElement("li");
      li.dataset.id = n.id;
      li.classList.toggle("active", n.id === activeId);
      const name = document.createElement("span");
      name.className = "name";
      name.textContent = n.title || "Untitled";
      const del = document.createElement("button");
      del.type = "button";
      del.className = "delete";
      del.title = "Delete note";
      del.textContent = "×";
      li.append(name, del);
      return li;
    }),
  );
  return notes;
}

/** Update one entry's label without a round trip (while the title is being typed). */
export function setSidebarTitle(id: string, title: string): void {
  const name = list.querySelector(`li[data-id="${id}"] .name`);
  if (name) name.textContent = title || "Untitled";
}

export function setActive(id: string): void {
  activeId = id;
  for (const li of list.querySelectorAll<HTMLLIElement>("li")) {
    li.classList.toggle("active", li.dataset.id === id);
  }
}

export function initSidebar(open: (id: string) => void, afterDelete: (id: string) => void): void {
  onOpen = open;
  list.addEventListener("click", async (e) => {
    const target = e.target as HTMLElement;
    const li = target.closest("li");
    if (!li?.dataset.id) return;
    const id = li.dataset.id;
    if (target.classList.contains("delete")) {
      // Two-step delete: first click arms, second click (within 3 s) deletes.
      if (!target.classList.contains("armed")) {
        target.classList.add("armed");
        target.textContent = "Delete?";
        setTimeout(() => {
          target.classList.remove("armed");
          target.textContent = "×";
        }, 3000);
        return;
      }
      await invoke("delete_note", { id });
      afterDelete(id);
      return;
    }
    onOpen(id);
  });
  $("new-note").addEventListener("click", async () => {
    const id = await createNote();
    await refreshSidebar();
    onOpen(id);
  });
  $("toggle-sidebar").addEventListener("click", () => document.body.classList.toggle("no-sidebar"));
}
