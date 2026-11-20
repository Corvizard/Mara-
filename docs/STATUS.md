# Status

_Last updated: 2026-11-20 by Claude Code / claude-opus-5-5_

## Current state

- Works (mara): canvas v1 (text, ink, pan/zoom, per-action undo, autosave) + **images** (paste, drop, button) in an **append-only note container** (plan 0003, ADR 0009). Runs on Linux (KDE/WebKitGTK) and **Android** (emulator, real touch). Phone layout. `just check` green (16 core + 4 app tests, 33 UI checks, boundary). Release 5.97 MB. CI green on GitHub.
- In progress: plan 0005 (sync phase 1, builds: mara-sync, mara-server). Done: server (`a95cb45`), client + engine + two-device tests (`4155755`), app integration + sync UI + UI-bundle boundary check (`3bfc618`). Left: step 6 real-app check (two instances + local server), step 7 docs (ADR, SELF_HOSTING.md).
- Broken / known issues: not yet tried by the user by hand. On Android, image bytes cross IPC as JSON (slower for big photos). mara and mara-sync get separate data dirs on Android (ADR 0007 carry-over undecided there). Windows untested (no machine; CI is Ubuntu only).
- Next up (priority order):
  1. User tries mara by hand (`just run`); collect UX feedback.
  2. Review draft `docs/plans/0005-sync-phase1-plain.md` (builds: mara-sync, mara-server): server + plain sync.
  3. Folders.
  4. Windows CI job (build only), if wanted.

## Start here

- `docs/plans/0003-note-container-and-images.md` (Log): what was built, the Android IPC bug.
- `docs/decisions/0009-note-container.md`: note file format.
- `docs/dev/ANDROID.md`: Android build and headless touch testing.

## Blocked / waiting on the user

- Hands-on feedback on mara (canvas + images).
- Approval of plan 0005 (sync phase 1) and its dependencies.

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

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
