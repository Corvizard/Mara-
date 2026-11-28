// The open note's live Yjs document. Every local change is streamed to Rust, which keeps
// its own copy and saves it (ADR 0008).
import * as Y from "yjs";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Item = Y.Map<unknown>;
export interface Page {
  w: number;
  h: number;
}
export interface Stroke {
  id: string;
  points: number[]; // x0, y0, x1, y1, ...
  color: string; // "fg" = theme foreground
  width: number;
}

/** Transaction origin for loading saved bytes: not sent back, not undoable. */
const LOAD = Symbol("load");
/** Origin for edits from another device (mara-sync): Rust already has them; not undoable. */
const REMOTE = Symbol("remote");

export class NoteDoc {
  readonly doc = new Y.Doc();
  readonly meta = this.doc.getMap<unknown>("meta");
  readonly items = this.doc.getMap<Item>("items");
  readonly strokes = this.doc.getArray<Stroke>("strokes");
  readonly undo: Y.UndoManager;
  private queue: Promise<unknown> = Promise.resolve();

  private constructor(
    readonly id: string,
    bytes: Uint8Array,
  ) {
    Y.applyUpdate(this.doc, bytes, LOAD);
    // Tracks local edits (origin null) only; groups rapid edits such as typing.
    this.undo = new Y.UndoManager([this.items, this.strokes]);
    this.doc.on("update", (update: Uint8Array, origin: unknown) => {
      if (origin !== LOAD && origin !== REMOTE) this.send(update);
    });
  }

  static async open(id: string): Promise<NoteDoc> {
    const bytes = await invoke<ArrayBuffer>("open_note", { id });
    return new NoteDoc(id, new Uint8Array(bytes));
  }

  /** Apply an edit made elsewhere (another device). */
  applyRemote(update: Uint8Array): void {
    Y.applyUpdate(this.doc, update, REMOTE);
  }

  get title(): string {
    return (this.meta.get("title") as string | undefined) ?? "";
  }

  set title(value: string) {
    this.meta.set("title", value);
  }

  /** The note's folder, "" for the top level (ADR 0014). Like the title, not undoable. */
  get folder(): string {
    return (this.meta.get("folder") as string | undefined) ?? "";
  }

  set folder(value: string) {
    if (value) this.meta.set("folder", value);
    else this.meta.delete("folder");
  }

  /** Fixed page size in canvas units (top-left at 0, 0), or null for the infinite canvas.
   *  Kept in `meta`, so it isn't undoable (plan 0007). */
  get page(): Page | null {
    const p = this.meta.get("page") as Page | undefined;
    return p && p.w > 0 && p.h > 0 ? { w: p.w, h: p.h } : null;
  }

  set page(p: Page | null) {
    if (p) this.meta.set("page", { w: Math.round(p.w), h: Math.round(p.h) });
    else this.meta.delete("page");
  }

  /** Next z-index, so new items land on top. */
  nextZ(): number {
    const z = ((this.meta.get("topZ") as number | undefined) ?? 0) + 1;
    this.meta.set("topZ", z);
    return z;
  }

  /** Close the current undo step, so the next edit becomes its own step. Typing groups
   *  edits made in quick succession; distinct actions (a stroke, a move) must not. */
  endStep(): void {
    this.undo.stopCapturing();
  }

  /** Store image bytes in this note's file; returns the blob ID (SHA-256, hex). Rust
   *  rejects anything that isn't a supported image. */
  async addBlob(bytes: Uint8Array): Promise<string> {
    await this.flushed(); // keep file order = edit order
    return invoke<string>("add_blob", bytes, { headers: { "note-id": this.id } });
  }

  /** URL the webview loads an image from (served by Rust, ADR 0009). */
  blobUrl(blob: string): string {
    return convertFileSrc(`${this.id}/${blob}`, "mara");
  }

  /** Updates go out one at a time, in order. */
  private send(update: Uint8Array): void {
    this.queue = this.queue
      .then(() => invoke("apply_update", update, { headers: { "note-id": this.id } }))
      .catch((e) => console.error("mara: edit not saved", e));
  }

  /** Resolves once every edit so far has reached Rust. */
  flushed(): Promise<unknown> {
    return this.queue;
  }

  destroy(): void {
    this.undo.destroy();
    this.doc.destroy();
  }
}
