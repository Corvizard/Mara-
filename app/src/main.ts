// Mara entry point: wires the note list, the canvas and the keyboard together.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { attachCanvas, canvasKey, deleteSelected, finishEditing, fitView, selectAll, zoomBy, zoomPercent, zoomReset, zoomTo } from "./canvas";
import { copySelection, cutSelection, duplicateSelection, initClipboard } from "./clipboard";
import { NoteDoc } from "./doc";
import { $, isTyping, narrow } from "./dom";
import { initExportPanel } from "./export";
import { initImages } from "./images";
import { initNoteMenu, toggleGrid } from "./notemenu";
import { initPage } from "./page";
import { createNote, initSidebar, refreshSidebar, setActive, setSidebarTitle } from "./sidebar";
import { initTextBar, toggleStyle } from "./textbar";
import { applyTheme, initAppearance, loadPictures } from "./theme";
import { caretOnly } from "./textbox";
import { initTools, setTool } from "./tools";

const titleInput = $<HTMLInputElement>("title");
const LAST = "mara.lastNote";

let current: NoteDoc | null = null;
let opening: Promise<void> = Promise.resolve();

const APP_NAME = import.meta.env.VITE_MARA_SYNC ? "Mara Sync" : "Mara";

/** The window (and taskbar) shows the open note: "Groceries — Mara". */
function showTitle(title: string): void {
  const text = `${title || "Untitled"} — ${APP_NAME}`;
  document.title = text;
  // Never let the window title stop a note from opening: outside Tauri (tests) the window
  // API throws synchronously, and inside it the call can be refused.
  try {
    getCurrentWindow()
      .setTitle(text)
      .catch(() => {});
  } catch {
    /* no Tauri window */
  }
}

function remember(id: string): void {
  try {
    localStorage.setItem(LAST, id);
  } catch {
    /* storage unavailable: just don't remember */
  }
}

function recalled(): string | null {
  try {
    return localStorage.getItem(LAST);
  } catch {
    return null;
  }
}

/** Open a note. Serialized so rapid clicks can't interleave two opens. */
function openNote(id: string): Promise<void> {
  opening = opening.then(async () => {
    if (current?.id === id) return;
    if (current) {
      await current.flushed(); // every edit reaches Rust before it switches notes
      current.destroy();
      current = null;
    }
    const note = await NoteDoc.open(id);
    current = note;
    attachCanvas(note);
    titleInput.value = note.title;
    showTitle(note.title);
    // The title and folder can change without typing here (another device, in mara-sync;
    // a folder move from the note list).
    note.meta.observe((e) => {
      if (document.activeElement !== titleInput) titleInput.value = note.title;
      setSidebarTitle(note.id, note.title);
      showTitle(note.title);
      if (e.keysChanged.has("folder")) void note.flushed().then(refreshSidebar);
    });
    setActive(id);
    remember(id);
    if (narrow()) document.body.classList.add("no-sidebar"); // overlay closes after picking
  });
  return opening.catch((e) => console.error("mara: could not open note", e));
}

titleInput.addEventListener("input", () => {
  if (!current) return;
  current.title = titleInput.value;
  setSidebarTitle(current.id, titleInput.value);
  showTitle(titleInput.value);
});
titleInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") titleInput.blur();
});

async function afterDelete(id: string): Promise<void> {
  if (current?.id === id) {
    current.destroy();
    current = null;
  }
  const notes = await refreshSidebar();
  await openNote(notes[0]?.id ?? (await createNote()));
  if (!notes.length) await refreshSidebar();
}

window.addEventListener("keydown", (e) => {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key.toLowerCase() === "z" && current) {
    e.preventDefault(); // one undo history for everything, including typing
    if (e.shiftKey) current.undo.redo();
    else current.undo.undo();
    return;
  }
  if (mod && e.key.toLowerCase() === "y" && current) {
    e.preventDefault();
    current.undo.redo();
    return;
  }
  if (mod && !e.altKey && appShortcut(e)) {
    e.preventDefault();
    return;
  }
  if (canvasKey(e)) return;
  if (mod || e.altKey || isTyping()) return;
  const key = e.key.toLowerCase();
  if (key === "s" || key === "v") setTool("select");
  if (key === "t") setTool("text");
  if (key === "d") setTool("draw");
  if (key === "e") setTool("erase");
  if (key === "f") fitView();
  if (key === "g") toggleGrid();
});
window.addEventListener("keyup", (e) => canvasKey(e));

// A file or link dropped where nothing takes it (note list, header, toolbar) would make the
// webview open it in place of the app, with no way back. Refuse it; lib.rs also blocks
// navigation to files.
for (const type of ["dragover", "drop"] as const) {
  window.addEventListener(type, (e) => {
    const dt = e.dataTransfer;
    if (e.defaultPrevented || !dt?.types.some((t) => t === "Files" || t === "text/uri-list")) return;
    e.preventDefault();
    dt.dropEffect = "none";
  });
}

/** Ctrl/Cmd shortcuts (plan 0011). Returns true when the key was handled. */
function appShortcut(e: KeyboardEvent): boolean {
  const key = e.key.toLowerCase();
  // Anywhere, even while typing.
  if (key === "n") {
    void newNoteHere();
    return true;
  }
  if (key === "\\") {
    document.body.classList.toggle("no-sidebar");
    return true;
  }
  if (key === "f") {
    document.body.classList.remove("no-sidebar");
    $<HTMLInputElement>("search").focus();
    $<HTMLInputElement>("search").select();
    return true;
  }
  if (key === "=" || key === "+") {
    zoomBy(1.25);
    return true;
  }
  if (key === "-") {
    zoomBy(1 / 1.25);
    return true;
  }
  if (key === "0") {
    zoomReset();
    return true;
  }
  // Whole-box text styles (plan 0012), also while typing in the box.
  // Not while typing in a field outside the canvas (search, a name).
  const inField = isTyping() && !document.activeElement?.closest(".item");
  if ((key === "b" || key === "i" || key === "u") && !e.shiftKey && !inField && toggleStyle(key)) return true;
  // In a canvas text box with nothing highlighted (just the caret), Ctrl+C and Ctrl+D act
  // on the box itself and end editing, so Ctrl+V then pastes the box. With text
  // highlighted they copy the text as usual. Ctrl+X never cuts a whole box this way.
  if ((key === "c" || key === "d") && caretOnly()) {
    const done = key === "c" ? copySelection() : duplicateSelection();
    if (done) finishEditing();
    return done;
  }
  // Canvas only: in a text field these keep their usual meaning.
  if (isTyping()) return false;
  if (key === "a") {
    selectAll();
    return true;
  }
  if (key === "c") return copySelection();
  if (key === "x") return cutSelection();
  if (key === "d") return duplicateSelection();
  return false;
}

/** Ctrl+N: a new note in the open note's folder. */
async function newNoteHere(): Promise<void> {
  const id = await createNote(current?.folder ?? "");
  await refreshSidebar();
  await openNote(id);
}

/** What the sync UI (mara-sync build only) needs from the app. */
export interface AppHooks {
  current: () => NoteDoc | null;
  refreshNotes: () => Promise<unknown>;
  noteDeleted: (id: string) => Promise<void>;
}

/** Undo/redo/delete buttons: the only way on touch screens (no keyboard shortcuts). */
/** On phones the note list floats over the canvas: tapping anywhere outside it closes it. */
function initSidebarDismiss(): void {
  $("main").addEventListener(
    "pointerdown",
    (e) => {
      if (!narrow() || document.body.classList.contains("no-sidebar")) return;
      if ((e.target as HTMLElement).closest("#toggle-sidebar")) return; // the toggle handles itself
      document.body.classList.add("no-sidebar");
    },
    true,
  );
}

function initEditButtons(): void {
  // pointerdown + preventDefault keeps focus (and the selection) where it is.
  const hold = (e: Event) => e.preventDefault();
  for (const id of ["undo", "redo", "delete-item"]) $(id).addEventListener("pointerdown", hold);
  $("undo").addEventListener("click", () => current?.undo.undo());
  $("redo").addEventListener("click", () => current?.undo.redo());
  $("delete-item").addEventListener("click", () => deleteSelected());
}

async function start(): Promise<void> {
  applyTheme();
  void loadPictures();
  if (narrow()) document.body.classList.add("no-sidebar");
  initTools();
  initTextBar();
  initImages();
  initEditButtons();
  initClipboard();
  initZoomControls();
  initPage(() => current);
  initNoteMenu();
  initExportPanel();
  initAppearance();
  initSidebarDismiss();
  initSidebar({ open: (id) => void openNote(id), afterDelete: (id) => void afterDelete(id), current: () => current });
  let notes = await refreshSidebar();
  if (!notes.length) {
    await createNote();
    notes = await refreshSidebar();
  }
  const last = recalled();
  await openNote(notes.some((n) => n.id === last) ? last! : notes[0].id);

  // mara-sync only: Vite replaces the flag at build time, so in the mara build this
  // branch and the sync UI module are removed from the bundle entirely.
  if (import.meta.env.VITE_MARA_SYNC) {
    const { initSync } = await import("./sync/panel");
    initSync({ current: () => current, refreshNotes: refreshSidebar, noteDeleted: afterDelete });
  }
}

void start();

/** The toolbar's zoom: −/+ step by 10 points; clicking the percentage turns it into a field
 *  (Enter applies, Escape or leaving it cancels). */
function initZoomControls(): void {
  const label = $("zoom");
  const field = $<HTMLInputElement>("zoom-input");
  const step = (d: number): void => zoomTo((Math.round(zoomPercent() / 10) + d) * 10);
  $("zoom-out").addEventListener("click", () => step(-1));
  $("zoom-in").addEventListener("click", () => step(1));
  const close = (): void => {
    field.hidden = true;
    label.hidden = false;
  };
  label.addEventListener("click", () => {
    field.value = String(zoomPercent());
    label.hidden = true;
    field.hidden = false;
    field.focus();
    field.select();
  });
  field.addEventListener("keydown", (e) => {
    e.stopPropagation(); // typing here isn't a canvas shortcut
    if (e.key === "Enter") {
      const v = Number.parseFloat(field.value.replace(",", "."));
      if (Number.isFinite(v) && v > 0) zoomTo(v);
      close();
    } else if (e.key === "Escape") close();
  });
  field.addEventListener("blur", close);
}
