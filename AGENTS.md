# AGENTS.md

Instructions for any AI agent working in this repo (OpenCode, Claude Code, Codex, Cline,
Continue, Copilot, local models). You start with no memory of earlier sessions; this file
and `docs/` are the memory. Humans: this is also the fastest way to get oriented.

## 0. Start of every session

1. Read `AGENT_SETTINGS.md`. These are the user's settings: its values override every
   default in this file and in `docs/`. References like `handoff.every_n_commits` below
   point to it.
2. If `docs/PROJECT.md` contains `intake: PENDING`, run the intake interview in
   `docs/procedures/intake.md` before any other work, unless the user says to skip it.
3. Read `docs/PROJECT.md`, `docs/STATUS.md`, and any plan in `docs/plans/` with
   `status: in-progress`.
4. Profile docs: if `docs/re/` exists read `docs/re/WORKFLOW.md`; if `docs/dev/` exists read
   `docs/dev/WORKFLOW.md`.
5. If `verification.run_checks_before_done` is true, run `just check` before changing
   anything, so you know which failures were already there.
6. Knowledge base: before your first step on a task, search the shared library (§8) with
   `just kb-search <specific terms>`, and again whenever §8 says to. Read only the matching
   entry's line range, not the whole topic.
7. Skills: read any skills listed in `skills.preload`. If your tool has no native skill
   support, skim `~/AI_BASE/skills/INDEX.md` and project `.claude/skills/` so you know
   what exists (see §7).

## 1. Quick facts

<!-- Filled in during intake. Keep accurate; update in the same commit when they change. -->

- Project: Mara, a local-first, end-to-end encrypted freeform canvas notes app with optional self-hosted sync (`docs/PROJECT.md`)
- Profiles: see `docs/PROJECT.md` frontmatter
- Stack / target: Tauri 2 + Rust core (crypto, sync, file format); Linux, Windows, Android first. License AGPL-3.0
- Setup: `just setup` · Build: `just build` (mara + mara-sync) / `just build-server` · Test: `just test` (Rust) / `just test-ui` (Playwright, UI) · Lint: `just lint` · Run: `just run` / `just run-sync` · Boundary: `just boundary` · All: `just check`
- Layout: `crates/mara-core` (format + save/load), `crates/mara-sync`, `crates/mara-server`, `app/` (Tauri 2; `src-tauri/` Rust, `src/` plain TS + Vite)
- Notes data: `~/.local/share/mara/notes/` on Linux (all builds share it); Android: app sandbox `mara/notes` (`adb exec-out run-as org.mara.app …`)
- Android: two packages, `org.mara.app` (`just apk-test`) and `org.mara.sync` (`just apk-sync`, emulator `just apk-sync-emu`); mara emulator build `cd app && npx tauri android build --debug --apk --target x86_64`; emulator AVD `duels_alpha`; see `docs/dev/ANDROID.md`
- Sync dev: `just server` (local mara-server on :8787; `mara-server add-user NAME --data mara-data` reads the password on stdin), `just run-sync`; `MARA_DATA_DIR=<dir>` (debug builds) runs a second instance with its own data. Self-hosting: `docs/SELF_HOSTING.md`
- GitHub CLI: `gh` in `~/.local/bin` (signed in); `gh run list` shows CI
- Toolchain: Rust stable 1.100 (Arch `/usr/bin/cargo`; rustup also at `~/.cargo/bin`, not on PATH), Node 24 + npm, Tauri 2.12
- Git host: GitHub `Corvizard/Mara-` (origin over SSH)
- Important paths outside the repo: none yet

## 2. Repository map

| Path | Purpose |
|------|---------|
| `AGENTS.md` | Rules for agents (this file). Other tools' instruction files point here. |
| `AGENT_SETTINGS.md` | The user's settings: handoff frequency, autonomy, style. |
| `docs/PROJECT.md` | The brief: goals, constraints (written at intake). |
| `docs/STATUS.md` | Current state + session log. **The handoff file.** |
| `docs/ARCHITECTURE.md` | How the parts fit together. |
| `docs/decisions/` | ADRs: why things are the way they are. |
| `docs/plans/` | Plans for multi-step work, written before coding. |
| `docs/procedures/` | Step-by-step procedures (intake, adoption, ...). |
| `docs/adoption/` | One-time report from adopting AI_BASE into an existing project; exists until its merge is done. |
| `docs/re/`, `re/` | Reverse-engineering notes and scripts (profile `re`). |
| `docs/dev/` | Development workflow (profile `dev`). |
| `justfile` | The one entry point for setup/build/test/lint/run. |
| `.claude/skills/` | Project skills (shared library: `~/AI_BASE/skills/`). |
| `scripts/agent/settings.py` | Reads AGENT_SETTINGS.md: `show`, `get`, `handoff-due`, `sync-permissions`. |

## 3. Working rules

- **Autonomy:** follow the `autonomy` settings. `allow` means go ahead; `ask` means ask first
  and wait; `deny` means don't, and tell the user the command to run themselves.
- **Look before asking.** If the repo, git history, or tools can answer it, check. Ask the
  user about intent, preferences, and anything irreversible.
- **Spend context deliberately.** Per `context.*` and §9: read the index or map first, then
  only the section that answers the question. Leave exact pointers for the next agent.
- **Plan before big work.** If a task touches more than `planning.plan_first_files` files
  or spans sessions, write a plan in `docs/plans/` from `TEMPLATE.md`. If
  `planning.plan_needs_approval` is true, wait for approval.
- **Small, verified steps.** Run the relevant checks after each step.
- **Match the surrounding code.** Same naming, comment density, idioms. No drive-by reformatting.
- **Never commit** secrets, credentials, `.env` files, or large binaries (RE: never original
  target files or game assets).
- **Challenge, don't just comply.** The user wants a collaborator, not an order-taker. When
  they propose an idea, a design, or a rule, judge it on its merits: say plainly where you
  disagree or see blind spots (scope, cost, how it will be verified, cases it gets wrong),
  back it with evidence or a quick measurement when you can, and offer a stronger
  alternative or wording. Do the same for the project's own rules and docs: propose
  refinements instead of silently following a weak rule. Then respect the user's decision.
  The breakdown questions are in the master skill `stress-test-ideas`.
- **Report honestly.** State what you verified and what you did not. Never say tests pass
  without running them. Label guesses as guesses.
- **Communication:** explain at the depth set by `communication.explanation_level`; ask
  questions as set by `communication.ask_style`.

## 4. Documentation rules

- If `docs.update_with_code` is true: when behavior, commands, or structure change, update
  the doc in the same commit.
- Write for a reader with no memory of this conversation: another model, or the user in six
  months.
- Record the *why*. Decisions at or above `docs.adr_threshold` get an ADR in
  `docs/decisions/` (copy `0000-template.md`, next number).
- One fact in one place; link instead of duplicating. Keep files short.
- Split a document by topic when it grows past ~200 lines; a reader should not need the
  whole file to find one fact.
- Absolute dates (`YYYY-MM-DD`), never "yesterday" or "last week".

## 5. Handoff

Hand off whenever a trigger in `handoff` fires: a finished task (`on_task_complete`),
`every_n_commits` commits without a STATUS.md update (check with `just handoff-due` after
committing), `every_n_plan_steps` ticked plan steps, context getting full
(`on_low_context`), or stopping work (`on_session_end`).

1. `docs/STATUS.md`: update "Start here" with 1–3 exact files/sections the next agent
   should open first, update "Current state", and add a session-log entry at the top (date,
   agent/model, done, unfinished, next step, **pointers**, **KB** (entries used and added,
   or "nothing transferable"), gotchas) at `handoff.entry_detail`
   depth. Keep at most `handoff.session_log_max` entries; move older ones to
   `docs/status-archive.md`. When `context.handoff_pointers` is true, a next step without a
   file and section is incomplete.
2. Tick finished steps in the active plan; set its status.
3. Commit (per `autonomy.commit_local`), or describe the uncommitted state in STATUS.md.
4. If `handoff.summary_to_user` is true, finish with a 3–5 line summary in chat.

The next agent has only the files. If it isn't written down, it didn't happen.

## 6. Commits

- Style per `commits.style` (`conventional`: `feat:`, `fix:`, `docs:`, `refactor:`, `test:`,
  `chore:`, `re:` for reverse-engineering notes).
- Size per `commits.granularity`; the message explains why.
- If `commits.agent_trailer` is true, add a trailer naming the agent, e.g.
  `Agent: claude-opus-5-5` or `Agent: qwen3-coder (OpenCode)`.

## 7. Tools

- **MCP `rea` (Reverse Engineer Anything)** is configured globally for every agent tool on
  this machine: binaries, decompilation, managed code, web/Electron, Frida/gdb runtime
  tracing, Android. If your tool doesn't show it, tell the user to run
  `python3 -I ~/AI_BASE/mcp/sync.py`.
- **Knowledge base `~/AI_BASE/knowledge`** is the shared, cross-project problem → solution
  library. Search it with `just kb-search <keywords>` before solving (§8). Read
  `knowledge/INDEX.md` only if `just` is unavailable. Writing follows `knowledge.update`.
- **`.ai-base`** records the AI_BASE template commit this project was last merged from;
  `~/AI_BASE/sync.sh --projects` (run from AI_BASE) uses it to merge template updates. Don't
  edit it. A `<file>.ai-base-merge` is a template change that conflicted with this project:
  apply the parts that fit to `<file>`, keep the project's intent where they clash, then
  delete the merge file and commit. Deleting it unapplied rejects the change.
- **`just`** is the task runner. Add a recipe instead of documenting a long command.
  Without `just`, run `python3 -I scripts/agent/settings.py <command>` directly.
- **Skills** are reusable procedures (`<name>/SKILL.md`). Project skills live in
  `.claude/skills/`; the shared master library lives in `~/AI_BASE/skills/` (linked into
  `~/.claude/skills/`, so Claude Code and OpenCode load both natively). Without native
  support: when a task matches a skill's description in `INDEX.md`, read its `SKILL.md`
  first and follow it.
- **Acquiring skills:** when you finish a procedure that will recur, or the user corrects
  how something should be done, act per `skills.capture`: `propose` means suggest a skill
  and write it on approval; `auto` means write it and tell the user. Follow the master
  skill `write-skill`. Put it in `skills.default_scope` unless it's clearly general (or
  clearly project-only).
- **`/intake` and `/handoff`** exist in Claude Code (`.claude/skills/`) and OpenCode
  (`.opencode/commands/`; OpenCode also loads `.claude/skills/`). In other tools, follow
  `docs/procedures/intake.md` and §5 above directly.

## 8. Knowledge base

`~/AI_BASE/knowledge/` is shared by every project: transferable problems and fixes, so you
do not solve the same problem twice. It is not project notes — target-specific facts stay in
`docs/` or `docs/re/`.

- **Consult before you start, not only when stuck.** Agents most often redo solved work
  when they don't think of it as debugging. If `knowledge.consult` is `auto` (default),
  search before you:
  - start a task, a plan step, or a procedure: test harness, tool or toolchain setup,
    tracing/instrumentation, porting, build, performance or packaging work;
  - debug or design a fix, and again when an approach fails;
  - ask the user how something should be done.
  If `ask`, ask first; if `off`, skip.
- **Search efficiently.** Query with a few specific terms: the technology plus the symptom
  or the exact error text (`just kb-search wine SuspendThread`, not `game hangs`). The
  result names file and line range: read only that range, never the whole topic or
  `INDEX.md`. If it misses, retry once with synonyms or the error text, then write
  "KB: no match" in one line and continue. When an entry applies, cite it (`file:lines`)
  in the plan, STATUS.md or the commit message, and follow it instead of re-deriving it.
- **Contribute while the evidence is fresh.** Act per `knowledge.update` (`auto`, the
  default: write the entry and tell the user; `propose`: suggest it, write on approval;
  `off`: skip) right after you:
  - fix a non-obvious problem;
  - rule out an approach that cost a real attempt (dead ends save the next agent the most);
  - are corrected by the user;
  - finish a procedure another project could reuse.
  Don't wait for the session to end.
- **Related vs new.** Search first. If a topic covers it, add a dated `##` entry or correct
  the entry that was wrong; never duplicate. New problem: `just kb-new "<Topic>"` (one
  topic per file). Keep a topic under ~200 lines; split it by sub-problem when it grows.
  Then commit it in AI_BASE: `git -C ~/AI_BASE add knowledge && git -C ~/AI_BASE commit -m
  "knowledge: <topic> (<project>)"`. Your project's commit does not include it.
- **What belongs.** Symptom, cause, solution, evidence, gotchas, source project, confidence
  (`confirmed` / `likely` / `hypothesis`). No secrets, credentials, target binaries, assets,
  or bulk decompiled output.
- **Retroactive import.** For projects that predate this framework, run
  `just kb-harvest <project-dir>`; it prints cited candidates, not full files. Curate them
  into entries. If `knowledge.harvest_from_projects` is `ask`, ask before scanning another
  project's files.
- `knowledge.use_master_library` lets you read the library even when `autonomy.outside_repo`
  is `ask`. `knowledge.update` governs writes, and `knowledge.harvest_from_projects` governs
  reading other projects: `auto`/`allow` is the user's permission for those paths, so do not
  ask again for them. `propose`/`ask` means ask first.
- Without `just`, use `python3 -I ~/AI_BASE/knowledge/kb.py search|new|harvest|index`.

## 9. Context discipline

Tokens are the budget. Read the smallest thing that answers the question.

- **Index first.** When `context.index_first` is true, read `docs/STATUS.md` → "Start here",
  then the index/map for the area (`docs/PROJECT.md`, a plan's context map, `knowledge/INDEX.md`,
  `skills/INDEX.md`). Open a full document only when the index says it is the right one.
- **Targeted reads.** When `context.targeted_reads` is true, use `rg -n` (or `just kb-search`)
  to find the line, then read only that section. Do not load a whole file to find one fact.
- **Point forward.** When `context.handoff_pointers` is true, every handoff and plan step
  names the exact file and heading/line the next agent should open. "Continue the work" is
  not a pointer.
- **Don't re-derive.** Cite the KB entry, ADR, or doc that settled a question instead of
  repeating the investigation in chat or STATUS.md. Link large evidence; don't paste it.

## 10. Project-specific rules

<!-- Grows over time. When the user corrects you or you hit a gotcha, add a one-line rule here. -->

- Design principles gate every change: efficiency, extensible, minimal, no over-engineering, privacy/ownership (`docs/PROJECT.md`).
- No brute-force guessing. When stuck, stop, reason, and research before trying another fix.
- Review existing work before building on it; fix a weak foundation first.
- On an *encrypted* sync target the host must never see plaintext (contents, names, structure; ADR 0003). Encryption is optional per target and must stay invisible to the user (ADR 0006). Never fall back to plain mode silently. Never invent crypto; use well-reviewed libraries.
- Keys and plaintext stay in the Rust core; the UI never handles them directly (ADR 0001).
- Core (crypto/sync/format) changes require tests; UI tests when practical.
- Verify platform-facing changes on the real webview (`just run`) and on Android; the Playwright stand-in can't see IPC or URL-encoding differences.
- Sync UI lives only in `app/src/sync/`, imported behind `import.meta.env.VITE_MARA_SYNC`; never import it statically (`just boundary` checks the mara bundle).
- Every finished user action ends its own undo step (`NoteDoc.endStep()`); forgetting it merges unrelated actions into one Ctrl+Z.
- Know which build every change targets (`mara`, `mara-sync`, `mara-server`; ADR 0007) and say so in plans and commits. Anything sync-, network- or auth-related stays out of `mara`; keep the core minimal. A shared change must justify its weight in the local build.
