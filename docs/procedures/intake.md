# Procedure: project intake interview

**Goal:** understand this project well enough that any future agent can work on it from the
files alone, and record that understanding in `docs/PROJECT.md` in your own words,
confirmed by the user.

**When:** `docs/PROJECT.md` has `intake: PENDING`, or the user asks for intake (`/intake` in
Claude Code). On a re-run, review the existing brief and ask only about what is missing,
stale, or contradicted by the code. If this project predates AI_BASE and was just adopted,
follow `docs/procedures/adopt.md` first, then run this interview in review mode.

## Step 1: Look before you ask

Gather what the repo can tell you so you only ask what it can't:

- File tree (2–3 levels), README, build/package files (`package.json`, `Cargo.toml`,
  `pyproject.toml`, `*.csproj`, `CMakeLists.txt`, ...), `git log --oneline -20`.
- Existing agent instruction files (`CLAUDE.md` with more than the `@AGENTS.md` line,
  `.cursorrules`, `.clinerules`, `.github/copilot-instructions.md`, `CONVENTIONS.md`).
  Their content gets merged in Step 3.
- Profiles from the PROJECT.md frontmatter. For `re`: which binaries/targets are present or
  referenced, any Ghidra/IDA/REA projects or scripts.
- Knowledge base: search the project's domain and symptoms (`just kb-search <topic>`, or
  `python3 -I ~/AI_BASE/knowledge/kb.py search <topic>`). Note relevant topics for
  `docs/PROJECT.md`; do not read whole topic files.

Draft your understanding privately. Anything you can answer from evidence becomes a
confirmation ("I see Rust + Bevy 0.14, correct?") instead of an open question.

## Step 2: Interview

- Ask in rounds of at most `intake.questions_per_round` numbered questions (in
  `AGENT_SETTINGS.md`), most important first, so the user can reply `1: ..., 3: skip`. If
  `communication.ask_style` is `one_at_a_time`, ask them one by one instead.
- Pre-fill what you found. Skip questions that don't apply. Ask follow-ups when an answer
  reveals something important.
- "Don't know / later" is a valid answer; record it under Open questions.
- At most `intake.max_rounds` rounds. Stop sooner if you could already write a useful brief.
- Plain text is fine. Use a structured question tool only for multiple-choice questions.

### Round A: Core (always)

1. In a sentence or two: what is this, and why does it exist?
2. What does success look like? First milestone vs. the eventual goal?
3. What is explicitly out of scope?
4. Who is it for (just you, a modding community, the public)? How will it be distributed?
5. What state is it in: what works, what's broken, what was tried and abandoned?
6. Hard constraints: platforms, language/engine versions, performance, licensing, deadlines?
7. What lives outside this repo that I should know about (install paths, assets,
   toolchains, docs, wikis, community Discords)?
8. Have you solved a related problem in another project? Name it; I will search the shared
   knowledge base before we start.

### Round B: Reverse engineering / modding (profile `re`)

1. Target: exact name, version/build (e.g. Steam build ID), platform/architecture, engine
   (Unity/Unreal/Source/custom)? Where is it installed?
2. Goal type: mod, binary patch, single-player trainer, file-format or protocol
   documentation, interoperability tool, preservation, full reimplementation?
3. Does the target auto-update? (Decides hard-coded addresses vs. signature scanning.)
4. Protections: DRM, anti-cheat, packers/obfuscation, online components? Any boundaries,
   e.g. offline only, never touch multiplayer or anti-cheat?
5. Delivery: mod loader/framework (BepInEx, MelonLoader, Reloaded-II, SKSE, UE4SS,
   Harmony...), DLL proxy/injection, patched files, asset replacement, standalone tool?
6. Preferred tools: Ghidra/IDA/Binary Ninja/rizin, x64dbg/gdb, Frida, Cheat Engine,
   dnSpy/ILSpy, REA? Existing databases or projects to reuse?
7. Prior knowledge: community research, symbols, known addresses/structs, file formats?
8. What may be committed or shared? (Default: no original binaries, assets, or bulk
   decompiled code in git.)

### Round C: Software development (profile `dev`)

1. Languages, frameworks, runtime versions, package manager?
2. How do you build, run, test, and deploy it today (exact commands)?
3. Architecture in a few sentences: main components, external services/APIs, data stores?
4. Testing expectations: tests for every change? Which kinds?
5. Git host and CI (GitHub / Gitea / none)? Branching style?
6. Config and secrets: where they live, what agents must never touch?

### Round D: Working agreement (always, last)

Show the current values from `AGENT_SETTINGS.md` and ask what to change:

1. Autonomy: may agents commit locally, push / open PRs, add dependencies, run the
   app/game/target, read or write outside the repo, without asking? (`autonomy`)
2. When should an agent write a plan for approval first? (`planning`)
3. How often should agents write handoffs: every task, every N commits, only at session
   end? How detailed? (`handoff`)
4. Explanation depth, and testing expectations? (`communication`, `verification`)
5. Coding and documentation style preferences? Pet peeves about AI-written code?
6. Knowledge base: should agents search it automatically, write entries automatically or
   with your OK, and may they import lessons from your other projects? (`knowledge.*`)

## Step 3: Write it down, in your own words

- `AGENT_SETTINGS.md`: set the Round D answers (your one standing permission to edit it,
  only for what the user just told you). Then run `just agent-sync` so harness
  permissions match.
- `docs/PROJECT.md`: fill every section, including **Relevant knowledge** (link KB topics,
  don't copy them). Synthesize; don't paste the transcript. Mark anything you inferred
  rather than were told as `(inferred)`.
- `AGENTS.md` §1 Quick facts: real commands, paths, stack. Project-specific rules you
  learned go in §10.
- `justfile`: replace placeholder recipes with real commands; delete the ones that don't
  apply and update Quick facts to match.
- Profile `re`: seed `docs/re/TARGETS.md` (hash reachable files with `sha256sum`) and seed
  FINDINGS/UNKNOWNS with prior knowledge.
- Decisions already made with a known reason: one ADR each in `docs/decisions/`.
- Merge pre-existing agent instruction files into AGENTS.md. Ask before replacing them with
  pointers to AGENTS.md.
- `docs/STATUS.md`: Current state, **Start here** (1–3 pointers), and the first session-log
  entry with a **Pointers** line.

## Step 4: Read back and confirm

If `intake.read_back` is true, give the user a summary of no more than 15 bullets: purpose,
goals, non-goals, constraints, changed settings, open questions. Ask: **"What did I get wrong or miss?"** Fix it, and
repeat once if needed.

## Step 5: Close

- Set the frontmatter to `intake: done YYYY-MM-DD by <agent/model>`.
- Commit (`docs: project intake`) if the agreement allows local commits; otherwise tell the
  user it is ready to commit.
