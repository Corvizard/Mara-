# Plan: Note container format + images

- status: done (approved 2026-11-20)
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-20
- builds: **mara** (core format and UI). The format is shared by every build, so mara-sync
  and mara-server inherit it; sync-specific parts are noted but not built here.

## Goal

Put images on the canvas (paste, drag-and-drop, or an "Image" button), stored **inside the
note file**, so a note stays one self-contained file. Along the way, fix the current
format's weakness: every save rewrites the whole note.

## Why the format must change first

Today a note file is one Yjs update, rewritten in full on every save (500 ms after edits).
That's fine for text and ink. With images it isn't:

- A note with 30 MB of photos would rewrite 30 MB every time you type a letter.
- Both the UI and Rust would hold every image in memory twice (Yjs in each).

## Decision (becomes ADR 0009)

**A note file is a small append-only container: a header, then records.**

```
"MARA" magic · format version (u8)
record: kind (u8) · length (u32 LE) · bytes
  kind 1 = Yjs update        (the canvas: items, text, ink; small)
  kind 2 = blob              (image bytes; content-addressed by SHA-256)
```

- **Saving appends** only the new Yjs update (a few bytes per edit). Adding an image appends
  one blob record, once.
- **Loading** reads the Yjs records into the doc and only *indexes* blobs (offset and
  length); image bytes are read when shown.
- **The Yjs doc stores references, not bytes:** an image item is
  `{kind: "image", blob: <sha256>, mime, x, y, w, h, z}`. Undo/redo just flips references.
- **Compaction** (on note open, when appended updates outnumber a threshold or deleted blobs
  exceed a share of the file) rewrites the file as one merged Yjs update plus the blobs still
  referenced, atomically (temp file + rename, as today).
- **Crash safety:** a torn final record (crash mid-append) is detected by its length and
  ignored on load, then truncated. Everything before it is intact.
- **Old files** (no `MARA` magic, so a raw Yjs update) are still read and get converted on
  the next save. Only test notes exist today, but this costs little.

Hashing needs SHA-256: the `sha2` crate (RustCrypto, MIT/Apache-2.0, pure Rust).
*Correction during execution:* this draft said Tauri already ships `sha2` in the app, but
it only uses it at build time (`tauri-codegen`), so it does add a little. See the Log.
This is a hash, not encryption, so the boundary check stays as is (it forbids crypto
*libraries* for encryption; `sha2` is not on its list).

### Alternatives considered

- **Image bytes inside the Yjs doc:** single file and syncs for free, but the full-rewrite
  and double-memory problems above get worse with every image.
- **SQLite file per note** (`rusqlite`, bundled): mature and crash-safe, with incremental
  writes, but it adds C code and about 1 MB to the binary for what roughly 200 lines of
  Rust do here.
- **A folder per note** (`note.mara/doc` + `blobs/`): simple, but no longer one file. Your
  brief says each note is self-contained, and on Linux and Windows a folder doesn't look
  like a file.

### What sync gets from this (later, mara-sync plan)

Yjs updates and blobs are separate records, so sync can send the small updates
immediately and transfer blobs by hash, once, only to devices that lack them. Encrypted
targets encrypt each record separately.

## Showing images in the UI

- Rust serves blobs through a custom URL scheme (`mara://`, via Tauri's
  `register_uri_scheme_protocol`), so images load on demand with the webview's normal caching. The UI builds
  URLs with `convertFileSrc`, which handles the platform difference (`mara://localhost/…`
  on Linux, `http://mara.localhost/…` on Windows and Android).
- CSP `img-src` gains exactly that scheme. Still no network access.
- **Adding:** paste (Ctrl+V with an image on the clipboard), drop image files on the canvas
  (Tauri's own drop handling is turned off so the page receives the files), or an "Image" toolbar
  button that opens a plain file picker (`<input type=file>`, so no dialog plugin is needed).
  Formats: PNG, JPEG, GIF, WebP, AVIF, anything the webview can show. Others are refused with a message.
- **On canvas:** move, resize (keeping aspect ratio; Shift resizes freely), delete, undo,
  like text. Same selection model.

## Dependencies to approve

- Rust: `sha2` (in `mara-core`).
- npm: none.

## Steps

- [x] 1. `mara-core/src/container.rs`: read/append/compact the record format; torn-tail recovery; legacy raw-Yjs read. Tests: round-trip, append-then-load, torn tail, compaction drops unreferenced blobs, legacy file.
- [x] 2. `Note`/`NoteStore`: `append_update`, `put_blob(bytes) -> hash` (deduplicated), `blob(hash)`; saving becomes append-only.
- [x] 3. App Rust: `add_blob` command (raw body → hash), `mara://` protocol handler (with `Content-Type`), compaction on open; autosave appends.
- [x] 4. UI: `image` item kind in `canvas.ts`; paste, drop and button input; aspect-locked resize.
- [x] 5. UI test: add image via file input, move, resize, undo, reopen (blob served by the stand-in).
- [x] 6. ADR 0009; update ARCHITECTURE, STATUS.

## Verification

- Core tests above, plus a size check: typing 100 characters in a note holding a 5 MB image
  grows the file by bytes, not megabytes.
- `just check` (UI test included) and the boundary check.
- Real app: add an image, quit, reopen, and it's still there; the note file contains it (one file).

## Risks and open questions

- Very large media (video) will want streaming (HTTP Range) from the protocol handler.
  That belongs to the video plan; the container already supports reading slices.
- Compaction thresholds are guesses (for example, compact when updates > 500 or dead blob
  bytes > 25%). Tune them once real notes exist.
- Images are stored as-is. Downscaling huge photos is a later, optional feature.

## Log

- 2026-11-20: drafted while the user was away; nothing built.
- 2026-11-20: approved and executed.
  - Bugs found and fixed: (1) a test-helper deadlock: in `yrs`, `get_or_insert_map` inside an open write transaction blocks forever (test code only; the helper now takes root refs first); (2) **real-app only:** `convertFileSrc` percent-encodes the path (`/` → `%2F`), so the image handler returned 400 and images didn't show on WebKitGTK. The UI test's stand-in didn't encode, so it passed. Fixed by decoding in the handler (Rust tests for both forms); the stand-in now encodes like the real thing.
  - Verified: 16 core tests + 3 handler tests; UI test 33 checks (add, 2:1 proportions, load via URL, aspect resize, undo/redo, non-image refused, reopen); real app on KDE/WebKitGTK via a temporary self-test (since removed): PNG over IPC → blob record in the file → `<img>` loaded 200x100 from `mara://`.
  - **Android (emulator, real touch input via adb):** found that *every edit was lost*: Tauri's Android IPC always uses `postMessage`, which turns `Uint8Array` payloads into JSON number arrays, and `apply_update`/`add_blob` only accepted raw bodies. Fixed with `body_bytes()` accepting both (Rust test). After the fix: double-tap → text → Escape → draw → force-stop → reopen: text and stroke persisted.
  - Phone layout: the sidebar is an overlay on narrow screens, the layout respects safe areas (status bar), and the toolbar scrolls sideways.
  - `mara` release: 5.97 MB (unchanged; `sha2` and the container cost ~nothing).
  - Not verified by a person: paste and drag-and-drop with real desktop input (no input tools on this machine); image picking on Android.
