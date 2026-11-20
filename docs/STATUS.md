# Status

_Last updated: 2026-11-20 by Claude Code / claude-opus-5-5_

## Current state

- Works (mara): canvas (text, ink, images, pan/zoom, undo, autosave) in append-only note containers; Linux and Android. Release 5.97 MB.
- Works (mara-sync + mara-server): **plain (unencrypted) sync** between devices through a self-hosted server (plan 0005, ADR 0010): live updates into the open note, images, deletes, settings panel. Verified with automated two-device tests and a real app instance. `docs/SELF_HOSTING.md`.
- In progress: nothing.
- Broken / known issues: not yet tried by the user by hand. `mara-sync` can't be built for Android yet (Android project tied to one app ID). No encryption yet (phase 2): the server can read notes. Server logs only grow (phase 3 adds snapshots). Windows untested.
- Next up (priority order):
  1. User tries mara and mara-sync by hand (`just run`, `just server` + `just run-sync`).
  2. Decide Android packaging for two variants (mara / mara-sync), needed before mara-sync on phones.
  3. Sync phase 2 plan: encrypted targets (keys, record/blob encryption, index note, recovery code).
  4. Folders.

## Start here

- `docs/plans/0005-sync-phase1-plain.md` (Log): what was built, bugs found, what's not done.
- `docs/decisions/0010-sync-protocol.md`: protocol and engine rules.
- `docs/SELF_HOSTING.md`: running the server.

## Blocked / waiting on the user

- Hands-on feedback (mara, mara-sync).
- Android packaging decision for mara-sync.
- Go-ahead to draft sync phase 2 (encryption).

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

### 2026-11-20 (sync phase 1): Claude Code / claude-opus-5-5

- Did: plan 0005 (builds: mara-sync, mara-server): server, client, engine, app sync thread + panel, UI-bundle boundary check, ADR 0010, SELF_HOSTING.md.
- Bugs fixed: stale server list undid local deletes; fresh notes re-sent their blank record.
- Unfinished: Android mara-sync (packaging decision); hands-on test by the user.
- Next step: user feedback; Android packaging decision; phase 2 plan.
- Pointers: `crates/mara-sync/src/engine.rs` (`sync_once`), `crates/mara-server/src/store.rs`, `app/src-tauri/src/sync.rs`, `crates/mara-server/tests/two_devices.rs`.
- Gotchas: never fetch yrs root types inside a write txn (bit twice); never `pkill -f` with a pattern that also appears in your own command line.

### 2026-11-20 (images + Android): Claude Code / claude-opus-5-5

- Did: plan 0003 (build: mara): container format, NoteFile, `add_blob`, `mara://` handler, image items (paste/drop/button), ADR 0009. Installed gh (signed in), Android NDK/targets/env; Android APK runs; phone layout.
- Bugs found and fixed: test-helper deadlock in yrs; `convertFileSrc` %2F (real app only); Android IPC delivers bytes as JSON (all Android edits were lost).
- Next step: user feedback; draft sync phase-1 plan.
- Pointers: plan 0003 Log, `app/src-tauri/src/notes.rs` (`body_bytes`, `serve_blob`), `crates/mara-core/src/{container,file}.rs`, `docs/dev/ANDROID.md`.
- Gotchas: never call `get_or_insert_*` inside an open yrs write txn; verify on the real webview and on Android, since the stand-in and desktop hide platform IPC differences.

### 2026-11-20 (canvas v1): Claude Code / claude-opus-5-5

- Did: plan 0002 (build: mara): NoteStore + IPC commands + autosave in Rust; Yjs canvas UI (text, ink, pan/zoom, undo); ADR 0008. Fixed undo merging distinct actions.
- Unfinished: hands-on test by the user. UI test now in repo (`app/tests/ui.test.mjs`, `just test-ui`).
- Next step: user feedback, then media format plan.
- Pointers: `app/src/canvas.ts`, `app/src-tauri/src/notes.rs`, `crates/mara-core/src/store.rs`, plan 0002 Log.
- Gotchas: Yjs UndoManager groups edits within 500 ms; call `endStep()` after each action. Tauri's per-app-ID data dir would split mara/mara-sync notes; use `data_dir()/mara`.

### 2026-11-20 (later): Claude Code / claude-opus-5-5

- Did: ADRs 0006 (optional invisible encryption), 0007 (mara / mara-sync / mara-server, developed in parallel; yrs stays in mara); LICENSE + README; GitHub remote `Corvizard/Mara-` over SSH; drafted scaffold plan.
- Unfinished: scaffold plan awaits approval.
- Next step: on approval, execute `docs/plans/0001-scaffold.md` steps 1–7.
- Pointers: `docs/plans/0001-scaffold.md`, `docs/decisions/0007-local-and-sync-builds.md`.
- Gotchas: Rust is Arch's package (no rustup), so Android targets need rustup; Android NDK not installed. HTTPS git remote has no credentials; use SSH.

### 2026-11-20 — Claude Code / claude-opus-5-5

- Did: adopted AI_BASE (`--dev`), installed pre-commit, ran intake; wrote brief and ADRs 0001–0005; imported/adopted sibling cavnit for reuse.
- Unfinished: no code; justfile recipes are still placeholders.
- Next step: LICENSE + README, then a scaffold plan.
- Pointers: `docs/PROJECT.md`, `docs/decisions/`, `AGENTS.md` §1 and §10.
- Gotchas: KB had no relevant topics; record new lessons as they come.
