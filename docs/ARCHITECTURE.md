# Architecture

> How the parts fit together. Update when the structure changes, not for every feature.
> Keep it under ~150 lines and link to code paths.

## Overview

**Canvas v1 (plan 0002), images in an append-only note container (plan 0003), sync with optional end-to-end encryption (plans 0005, 0006).** A Tauri 2 client (Linux, Windows, Android) with a web UI renders
the freeform canvas. **`mara` is the core app**: a Rust core that owns the note file format
and saving/loading, plus the canvas UI. Everything else is an addition (ADR 0007): the
`sync` feature adds networking, auth and optional encryption (`mara-sync`), and a separate
server stores each user's blobs (`mara-server`), encrypted where the target is.

## Components

| Component | Path | Responsibility |
|-----------|------|----------------|
| Rust core (`mara`) | `crates/mara-core` (`lib.rs` Note, `container.rs` file format, `file.rs` NoteFile, `store.rs` NoteStore) | Note format (Yjs doc + blobs in an append-only container, ADR 0009), saving and loading, notes directory with the note-list cache `index.tsv` and folders (ADR 0014) |
| App shell (Rust) | `app/src-tauri/src/` (`notes.rs`: commands, autosave, `mara://` image handler; `fonts.rs`: installed fonts; `files.rs`: linked local files, per-device list; `export.rs`: save an export where the user picks) | Holds the open note's yrs copy and file; appends edits; serves images; lists installed fonts (ADR 0015). Feature `sync` + `tauri.sync.conf.json` make it `mara-sync`; its Android side is the local plugin `app/src-tauri/plugins/nearby` (Android 17 local-network permission, plan 0020) |
| Canvas UI | `app/src/` (`doc.ts`, `canvas.ts`, `markdown.ts`, `textbox.ts`, `editor.ts`, `ink.ts`, `images.ts`, `clipboard.ts`, `page.ts`, `sidebar.ts`, `tools.ts`, `textstyle.ts`, `textbar.ts`, `arc.ts`, `colorpanel.ts`, `links.ts`, `audio.ts`, `grid.ts`, `export.ts`, `notemenu.ts`, `main.ts`; bundled fonts in `fonts/`) | Live Yjs doc, rendering, input, selection of items and strokes (plan 0011), clipboard, optional page size (ADR 0012), whole-box text styles (ADR 0015), text on an arc (ADR 0017), web links (ADR 0018), Markdown text boxes (ADR 0019) with colour, font and size on highlighted words (ADR 0028), audio notes (ADR 0020), pinch, grid snapping and PNG/Markdown export (ADR 0021); plain TS, no framework |
| Sync client (`mara-sync`, feature `sync`) | `crates/mara-sync` (`keys`, `proto`, `client`, `engine`, `peer`), `app/src-tauri/src/sync.rs`, `nearby.rs`, `app/src/sync/` | Login keys and master key (`keys`), plain/encrypted wire form (`codec`), HTTP client, pull/push engine in server IDs (ADR 0010, 0011), sync thread + settings UI; absent from `mara` (ADR 0007, `just boundary`) |
| Release (CI) | `.github/workflows/release.yml`, `scripts/sign-apk.sh`, `tauri.conf.json` `bundle` | `v*` tag → draft GitHub release: Linux, Windows, Android (if key secrets), server tarball (ADR 0016) |
| Sync server (`mara-server`) | `crates/mara-server` (`store.rs` disk layout, `lib.rs` HTTP API, `main.rs` CLI, `config.rs` settings + account codes, `limits.rs` abuse limits, `admin.rs` + `admin/` admin page, `internet.rs` + `tls.rs` + `upnp.rs` HTTPS, `email.rs`) | Accounts (sign-up modes, codes, password change, recovery), per-note record logs with snapshot compaction, blobs with collection, quotas; HTTPS and the admin page (ADR 0024); never reads content (ADR 0010, 0013, 0023, `docs/SELF_HOSTING.md`) |

## Data flow

- **`mara`:** edit on canvas → UI's Yjs doc → update bytes over IPC (`apply_update`) → Rust's yrs copy → appended to the note file after a 500 ms pause (ADR 0008, 0009). Opening returns the merged state.
- **Images:** paste/drop/button → bytes over IPC (`add_blob`, content-sniffed) → blob record appended once → item stores the hash → `<img src=mara://localhost/<note>%2F<hash>>` served by Rust.
- **Paste and drop on Linux:** WebKitGTK withholds pasted images (the AppImage's version) and dropped files from the page, so Rust reads them through GTK (`native_media.rs`; page side `nativemedia.ts`). The page gets a list and reads by index; it never supplies a path. Drops anywhere in the window are taken (`canvas.ts`), and `lib.rs` blocks navigation to `file:`.
- **Note order, folder order and folder colours** are per device (`folders.ts`, localStorage). An edit re-sorts the list at once (`sidebar.ts` `noteEdited`). **Selecting by touch:** hold an item (`canvas.ts` "Selecting by touch", `selectbar.ts`).
- **Nearby sync (`mara-sync`, plan 0020, ADR 0022):** paired devices on the same network sync directly, no server. `peer.rs` is the notes exchange (file tokens per peer, CRDT merge); `peer/group.rs` the device key and group of paired devices; `peer/link.rs` TLS 1.3 with raw public keys; `peer/nearby.rs` pairing by code and membership. `app/src-tauri/src/nearby.rs` runs it: a listener (port 8790 if free), mDNS `_mara._tcp` to find members (addresses remembered in `sync/nearby/addresses.json`), and a loop that syncs after an edit and at the chosen interval (15 s unless changed; ADR 0027). An optional tray (`tray.rs`, desktop) or foreground service (`background.rs` + `plugins/nearby` `SyncService`, Android), both off by default, keeps it running with the window closed or the app in the background. Server and nearby passes share `sync::NOTES_LOCK`; records that arrive from a peer are pushed on to the server like local ones.
- **`mara-sync` adds (ADR 0010):** a sync thread pulls new server records into note files (live into the open note → `mara-remote-update` event → UI), fetches missing images, then pushes images and local records written since the last push. On encrypted accounts the codec seals records and images and hides note and image IDs (ADR 0011). A device that is fully caught up on a note with ≥ 200 server records uploads its full state as one snapshot record that replaces them (ADR 0013).
- **Server on the internet (`mara-server`, plan 0021, ADR 0024):** one `Router` serves the home-network listener (plain HTTP) and, once internet access is on, a TLS listener (default `:8443`) whose certificate `tls.rs` gets and renews through ACME TLS-ALPN-01 on that same listener; `internet.rs` runs the setup (router forwarding via `upnp.rs`, staging check, real certificate) and resumes it at start. The admin page is a separate loopback-only listener (`admin.rs`; Host/Origin checks, no inline script). Sign-up (`/v1/signup*`) follows `config.json`'s mode; Mara Sync's `app/src/sync/panel.ts` asks the mode first (`showCreate`) and handles waiting and emailed-code states. A sign-up waiting for approval is kept in `sync/request.json` (owner-only; the password-derived `auth` and `kek`, never the password; plan 0024); the sync thread tries it every minute while not connected and turns it into `account.json` once approved.
- **Account (ADR 0013):** password change re-wraps the master key; a recovery code (shown once) can reset a forgotten password on encrypted accounts.

## External dependencies and integrations

- `yrs` 0.28 (MIT), `sha2` 0.11 (MIT/Apache-2.0, blob IDs), Tauri 2.12 (MIT/Apache-2.0); UI: `yjs` 13.6, `@tauri-apps/api` 2.12, Vite 8, TypeScript 6, no framework.
- `fontdb` 0.24 (MIT, installed font names, ADR 0015). Bundled fonts Inter, Literata, JetBrains Mono, Caveat (OFL; `app/public/licenses/`).
- `tauri-plugin-opener` (links open in the browser; capability scoped to `http(s)://` only) and `tauri-plugin-dialog` (pick local files and folders by path), both MIT/Apache, user-approved 2026-11-29 (plan 0016).
- CodeMirror 6 (`@codemirror/state`, `view`, `commands`, `language`, `lang-markdown`), `@lezer/markdown`, `@lezer/common`, `y-codemirror.next`: all MIT, user-approved 2026-11-29 (plan 0018, ADR 0019). The editor is a lazily loaded chunk.
- Tauri pulls in `tokio` (no `net` feature in `mara`). `scripts/check-boundary.sh` (`just boundary`, CI) fails if `mara` gains sync/network/crypto crates or tokio `net`.
- Crypto library choice is pending (sync plan); must be well reviewed and AGPL-compatible.

## Invariants and gotchas

- UI colours come only from six variables (`--bg`, `--fg`, `--muted`, `--panel`, `--line`, `--accent`; `styles.css` `:root`): new interface styles use them, or themes miss them. `theme.ts` (plan 0022) overrides them per device (`localStorage` `mara.theme`, with up to four backdrop pictures stored in IndexedDB by id (`pictures.ts`, plan 0024; up to 3840 px; `theme.ts` `loadPictures` loads them at start and moves pre-0024 data URLs in), each shown on the parts ticked for it, one picture per part: `backdrop.ts` sets each part's `--bd-*` (picture, size, place relative to the part) for its `::before` layer, marked `data-backdrop`; a new opaque panel needs `isolation` for the layer to sit under its content); Mara Sync can share the look across devices through a hidden note `appearance` (ADR 0025: `app/src-tauri/src/appearance.rs`, `app/src/sync/appearance.ts`; `theme.ts` `onThemeChanged`/`themeData`/`adoptTheme`; `notes.rs` `HIDDEN` keeps it out of the list); the dark set is written twice in `styles.css` (system and `data-theme="dark"`), keep both in step. Note content colours are the note's, never themed.
- On encrypted targets the host sees only ciphertext, including names and structure (ADR 0003); encryption is optional per target, keys come from the login password (ADR 0006).
- Notes live in `<data dir>/mara/notes/<id>.mara` for every build (not per-app-ID dirs). IDs are lowercase alphanumerics only (path-safe). Folders are `meta.folder` inside each note, not directories; `index.tsv` (rebuildable cache, validated by file size and mtime) and `folders.txt` (empty folders, local) sit beside the notes (ADR 0014).
- Drawings are always above items (images, text): `#items` is its own stacking context
  (`z-index: 0`) placed before `#ink` in `#world`, so an item's `z` orders items only. A
  UI test checks it (plan 0015). Among items, text boxes are always above media (images,
  videos, links, audio, files): their z-index is offset by `TEXT_LAYER` (`canvas.ts`
  `position`; user, 2026-11-30). Videos and players never take clicks: a click selects
  and moves; ▶ on the selected item, a double-click or K plays (`links.ts` `togglePlay`).
- Text styles are optional item keys; defaults are never stored, so a missing key means the default (ADR 0015).
- Undo is per action: finished actions call `NoteDoc.endStep()`; only typing groups (Yjs captures 500 ms).
- Note files: `"MARA"` + records (Yjs updates, SHA-256-addressed blobs); torn tails ignored; compaction on open (ADR 0009).
- Each note file is self-contained: one Yjs update, written atomically (temp file + rename) by `mara_core::Note::save`.
- The web view's CSP is `default-src 'self'`: the UI cannot reach the network either.
- `mara-sync`: one interval drives both sync loops (`sync::auto_interval`; `None` = manual only, then nothing syncs until "Sync now"). New sync triggers must check it. "Sync now" and focus reach the server at most once per 15 s (`MANUAL_GAP`; later requests are queued). Every pass is logged to `sync/log.json` (`sync_log.rs`; counts only, no note data). The first server pass waits for the window's `sync_now`, sent once its listeners are up, or events from it are lost (ADR 0027, KB `tauri-2-events.md`).
- `mara-sync`: updates and snapshots for encrypted targets are encrypted before leaving the device; compaction happens client-side (ADR 0005).
