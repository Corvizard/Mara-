# Status

_Last updated: 2026-11-20 by Claude Code / claude-opus-5-5_

## Current state

- Works (mara): canvas (text, ink, images, pan/zoom, undo/redo/delete buttons for touch, autosave); Linux and Android. Test APK for phones: `just apk-test` (sent to the user 2026-11-20). Release 5.97 MB.
- Works (mara-sync + mara-server): sync with **optional end-to-end encryption** (plans 0005, 0006; ADR 0010, 0011). Verified by automated two-device tests (plain and encrypted, plaintext scan) and real-app checks.
- In progress: nothing.
- Broken / known issues: mara-sync Android package not built yet (decided: two packages, ADR 0007). No password change or recovery code yet (phase 3); server logs only grow (phase 3 snapshots). Windows untested.
- Next up (priority order):
  1. User's phone test of the APK; fix what they find.
  2. Sync phase 3 plan: password change + recovery code, server snapshots/compaction.
  3. mara-sync Android package (second generated project).
  4. Folders (brings the encrypted index note).

## Start here

- `docs/plans/0006-sync-phase2-encryption.md` (Log), `docs/decisions/0011-encrypted-accounts.md`.
- `crates/mara-sync/src/codec.rs`: what the server sees.
- `docs/dev/ANDROID.md`: phone APK and emulator testing.

## Blocked / waiting on the user

- Phone feedback on the test APK.
- Go-ahead for sync phase 3.

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

### 2026-11-20 (phone APK + phase 2): Claude Code / claude-opus-5-5

- Did: touch buttons (undo/redo/delete), Android photo-picker fix, signed release test APK (sent); plan 0006 encrypted accounts (keys, codec, server key, engine in server IDs, app switch), ADR 0011.
- Bugs fixed: Android picked files readable only once; stale enabled Delete after the selection vanished.
- Next step: user's phone feedback; phase 3 plan.
- Pointers: `crates/mara-sync/src/{codec,keys,client}.rs`, `engine.rs::sync_once`, `crates/mara-server/tests/two_devices.rs`, `justfile` (`apk-test`).
- Gotchas: the plaintext scan must include file *names*; a test that can't fail proves nothing (mutation-check it).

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
