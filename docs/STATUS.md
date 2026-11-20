# Status

_Last updated: 2026-11-20 by Claude Code / claude-opus-5-5_

## Current state

- Works: AI_BASE template (dev profile) applied; pre-commit installed; intake done.
- In progress: nothing.
- Broken / known issues: `just setup/build/test/lint/run` are placeholders (fail on purpose) until scaffolding.
- Next up (priority order):
  1. Add `LICENSE` (AGPL-3.0) and a short README.
  2. Plan the repo layout and Tauri 2 + Rust core scaffold for the local-only app, with the `sync` feature seam (plan for approval first).
  3. Design the note file format (shared by all builds).
  4. Later, with sync: key-management details (ADR 0006).

## Start here

- `docs/PROJECT.md`: principles, goals, open questions.
- `docs/decisions/0001`–`0007`: stack, license, storage privacy, CRDT sync, optional invisible encryption, local/sync builds.

## Blocked / waiting on the user

- Nothing.

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

### 2026-11-20 — Claude Code / claude-opus-5-5

- Did: adopted AI_BASE (`--dev`), installed pre-commit, ran intake; wrote brief and ADRs 0001–0005; imported/adopted sibling cavnit for reuse.
- Unfinished: no code; justfile recipes are still placeholders.
- Next step: LICENSE + README, then a scaffold plan.
- Pointers: `docs/PROJECT.md`, `docs/decisions/`, `AGENTS.md` §1 and §10.
- Gotchas: KB had no relevant topics; record new lessons as they come.
