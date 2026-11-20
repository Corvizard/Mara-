# Status

_Last updated: 2026-11-20 by Claude Code / claude-opus-5-5_

## Current state

- Works: AI_BASE template (dev profile) applied; pre-commit installed; intake done; LICENSE (AGPL-3.0-or-later) + README; pushed to GitHub.
- In progress: nothing.
- Broken / known issues: `just setup/build/test/lint/run` are placeholders (fail on purpose) until scaffolding.
- Next up (priority order):
  1. Plan the repo layout and scaffold for all three builds: Tauri 2 + Rust core, `sync` feature, server crate (plan for approval first).
  2. Design the note file format (shared by all builds) and key-management details (ADR 0006), in parallel.

## Start here

- `docs/plans/0001-scaffold.md`: next work, awaiting approval.
- `docs/PROJECT.md`: principles, goals, open questions.
- `docs/decisions/0001`–`0007`: stack, license, storage privacy, CRDT sync, optional invisible encryption, local/sync builds.

## Blocked / waiting on the user

- Approval of `docs/plans/0001-scaffold.md` (and its dependency list).

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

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
