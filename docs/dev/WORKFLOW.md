# Development workflow

Applies to software work in this repo. Read it together with `AGENTS.md`.

## Loop

1. **Understand:** read the relevant code and tests first. Reproduce a bug before fixing it.
2. **Tests** per `verification.tests_required`: write or adjust a failing test, then make it pass.
3. **Verify:** if `verification.run_checks_before_done` is true, `just check` passes before
   work is called done. If a check was already
   failing before you started, say so; don't hide it or "fix" it by weakening the test.
4. **Document:** update docs in the same change.

## Code

- Follow existing patterns and the formatter. No drive-by refactors inside feature commits.
- Handle errors, or propagate them with context. Never swallow them silently.
- No dead code, commented-out blocks, or TODOs without an entry in `docs/STATUS.md`.
- Doc comments explain contracts and *why*, not what the next line does.
- Dependencies: per `autonomy.add_dependencies`. Prefer the standard library. Commit
  lockfiles.

## Git

- One branch per task: `feat/<slug>`, `fix/<slug>`. When agents work in parallel, give each
  one its own `git worktree`.
- Never rewrite published history.

## CI

- `.github/workflows/ci.yml` runs `just check`. Keep CI and local `just check` identical, so
  "passes locally" means "passes in CI".
