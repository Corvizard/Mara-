# Procedure: adopt AI_BASE in an existing project

**Goal:** add the template and shared knowledge base to a project that already has code,
docs, and possibly its own agent instructions — without losing or overwriting anything.

**When:** the project predates AI_BASE, or it has its own `AGENTS.md`/`CLAUDE.md`/rules and
you want the framework's handoff, settings, and knowledge tooling.

## Step 0: Protect the starting point

- `git status` — commit or stash existing work first. Adoption should be one reviewable
  change.
- Note the project's real commands (setup, build, test, lint, run) and where they are
  documented. You will need them in Step 4.
- If the project has no git repo, decide whether `apply.sh` creating one is acceptable.

## Step 1: Apply add-only, get the report

```bash
~/AI_BASE/adopt.sh <project-dir> --<profile> ...
# e.g. ~/AI_BASE/adopt.sh ~/Projects/old-fighter --re
```

`adopt.sh` runs `apply.sh` (which never overwrites) and writes
`docs/adoption/REPORT-<timestamp>.md`. The report lists:

- files added by the template;
- files **kept** because the project already had them;
- existing instruction files and configs that need a manual merge;
- the knowledge-harvest command and the finish checklist.

Preview without touching the project: add `--dry-run`. It prints the report to the terminal.

If `apply.sh` says a parent path is a file (for example `.claude` is a file), the report
lists it as **blocked**; fix that path by hand and re-run.

## Step 2: Merge existing instructions (do this first)

Read every existing instruction file the report lists: `AGENTS.md`, `CLAUDE.md`,
`.cursorrules`, `.cursor/rules/*`, `.clinerules/*`, `.continue/rules/*`,
`.github/copilot-instructions.md`, `GEMINI.md`, `CONVENTIONS.md`.

- Project facts (stack, commands, paths, target) go to `AGENTS.md` §1 Quick facts.
- Project rules, gotchas, and style corrections go to `AGENTS.md` §10 Project-specific
  rules.
- Long material goes to a `docs/` file, linked from `AGENTS.md`.
- Only after that content is safe, replace a duplicated file with a pointer
  (`CLAUDE.md` → `@AGENTS.md`, or the symlink `apply.sh` creates). **Ask the user before
  deleting or replacing an existing instruction file.**
- Keep anything the user wants to keep even if it duplicates the template; note it in the
  report.

## Step 3: Merge the configs that were kept

The report names any of these that existed before adoption:

- `justfile` — add the `kb-*`, `handoff-due`, `agent-sync`, and `agent-settings` recipes,
  then put the project's real commands in `setup/build/test/lint/run/check`. Keep custom
  recipes.
- `opencode.json` — add the `permission.bash` block from
  `~/AI_BASE/template/base/opencode.json` (or run `just agent-sync` after the block exists).
- `.claude/settings.json` — add the permissions and hooks from the template.
- `.pre-commit-config.yaml` — add the secret/large-file hooks.
- `AGENT_SETTINGS.md` — normally new; if it was kept, add the `knowledge:` and `context:`
  sections, then review the defaults with the user in Step 7.

## Step 4: Fold existing docs into the template docs

Move facts, don't duplicate them:

| Existing | Goes to |
|----------|---------|
| README summary/goals | `docs/PROJECT.md` Summary/Goals |
| Architecture notes, diagrams | `docs/ARCHITECTURE.md` |
| TODO, roadmap, current state | `docs/STATUS.md` Current state / plans |
| Design decisions and why | `docs/decisions/` (ADR) |
| Long reference material | its own `docs/` file, linked |

Keep the original file if it still serves a purpose; link both ways instead of copying.

## Step 5: Replace placeholder commands

- `justfile`: real `setup`, `build`, `test`, `lint`, `run`; `check` runs what CI runs.
- `AGENTS.md` §1: real commands and important paths.
- If the project has no tests or lint yet, say so in `docs/STATUS.md` rather than leaving a
  placeholder that looks green.

## Step 6: Import what the project already learned

```bash
python3 -I ~/AI_BASE/knowledge/kb.py harvest <project-dir>
```

Read the cited lines (STATUS gotchas, ADRs, plans, findings, matching commit messages).
Add only **transferable** lessons to `~/AI_BASE/knowledge/` per `knowledge.update`; keep
target-specific facts in the project. Re-run `kb.py index` or `sync.sh`.

Also search the KB for the project's domain before intake so the brief can link relevant
topics.

## Step 7: Intake in review mode

If `docs/PROJECT.md` exists without `intake: PENDING`, ask the agent to run the intake in
review mode (`docs/procedures/intake.md`). It should review the existing brief and ask only
about what is missing, stale, or contradicted by the code. If `PROJECT.md` is new, add
`intake: PENDING` and run it normally.

The interview records the autonomy, knowledge, and context settings in
`AGENT_SETTINGS.md`; approve them explicitly.

## Step 8: Verify

```bash
just agent-settings      # parsed settings; a typo shows here
just handoff-due         # OK/DUE
just kb-search <topic>   # knowledge path works
git status               # review the adoption diff
```

- `pre-commit install` if pre-commit is installed.
- Start a fresh agent session and ask: *"What is this project, what state is it in, what's
  next, and what knowledge applies?"* It should answer from the files and the KB.
- Delete `docs/adoption/REPORT-*.md` after the merge; commit the adoption.

## Gotchas

- **Never overwrite to "get the template version".** A kept file may contain the project's
  only record of a real rule. Merge, then replace with a pointer.
- **`apply.sh` may create a git repo.** If the folder is inside another repo, that is
  deliberate; confirm before adopting.
- **Existing `AGENTS.md` is not the template's.** Do not assume §10 exists; add it as part
  of the merge.
- **Do not copy project secrets into the global KB.** The knowledge base is shared by every
  project.

## Done when

The project has the template files, its original instructions are merged (not lost), the
real commands are in `justfile`/`AGENTS.md`, relevant KB topics are linked, intake is
complete, and the adoption diff is one reviewed commit.
