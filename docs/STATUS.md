# Status

_Last updated: 2026-11-20 by Claude Code / claude-opus-5-5_

## Current state

- Works: canvas v1 in `mara` (plan 0002): notes list, text boxes anywhere, draw/erase, move/resize/delete, pan/zoom, per-action undo/redo, invisible autosave. `just check` passes (8 core tests, both builds, boundary). Release binary 6.0 MB.
- In progress: nothing.
- Broken / known issues: Android not set up (NDK missing; rustup at `~/.cargo/bin` not on PATH). Not yet tried by the user by hand. CI result unknown (private repo, no `gh`).
- Next up (priority order):
  1. User tries canvas v1 by hand; collect UX feedback.
  2. Decide whether to keep the Playwright UI test in the repo (needs Playwright as a dev dependency).
  3. Embedded media format (images first), then folders.
  4. mara-sync / mara-server plans (in parallel): server form, transport, key details (ADR 0006).

## Start here

- `docs/plans/0002-canvas-v1.md`: what was built, deviations, verification (Log).
- `docs/decisions/0008-ui-holds-live-doc.md`: how edits flow and get saved.
- `docs/ARCHITECTURE.md`: component map with paths.

## Blocked / waiting on the user

- Hands-on feedback on canvas v1.

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

### 2026-11-20 (canvas v1): Claude Code / claude-opus-5-5

- Did: plan 0002 (build: mara): NoteStore + IPC commands + autosave in Rust; Yjs canvas UI (text, ink, pan/zoom, undo); ADR 0008. Fixed undo merging distinct actions.
- Unfinished: hands-on test by the user; Playwright test lives in the session scratchpad only.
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
