# Agent settings

The control panel for how agents behave in this project. **You edit this file.** Agents
read it at the start of every session, and its values override any default written in
`AGENTS.md` or `docs/`. A missing value means "use the default in the comment".

- Keep the format: `key: value`, one per line, `#` starts a comment. Allowed values are in
  the comments.
- Settings marked **(enforced)** are also enforced by the harness/scripts. After changing
  `autonomy`, run `just agent-sync` (or `python3 -I scripts/agent/settings.py sync-permissions`)
  so Claude Code and OpenCode permissions match.
- Agents never edit this file unless `autonomy.edit_agent_settings` allows it. Intake fills
  in `autonomy` and `communication` from your answers, with your OK.
- Defaults for new projects: `~/AI_BASE/template/base/AGENT_SETTINGS.md`.

```yaml
handoff:                      # when agents update docs/STATUS.md (AGENTS.md §5)
  on_task_complete: true      # after each finished task
  every_n_commits: 3          # (enforced) when this many commits lack a STATUS.md update; 0 = off
  every_n_plan_steps: 0       # after this many ticked plan steps; 0 = off
  on_low_context: true        # when the agent notices its context is getting full
  on_session_end: true        # before stopping work
  entry_detail: short         # short (3-8 lines) | detailed (adds commands run, files touched, dead ends)
  session_log_max: 15         # older entries move to docs/status-archive.md
  summary_to_user: true       # end each handoff with a 3-5 line summary in chat

intake:
  questions_per_round: 5
  max_rounds: 4
  read_back: true             # summarize and ask "what did I get wrong?" before finishing

autonomy:                     # allow | ask | deny
  commit_local: allow         # (enforced) git commit
  push: ask                   # (enforced) git push
  open_pr: ask                # (enforced) gh pr create
  add_dependencies: ask       # (enforced) npm/pip/uv/cargo/dotnet add ...
  run_target: ask             # run the app, launch the game, attach debuggers / Frida
  outside_repo: ask           # read or write files outside this project folder
  edit_agent_settings: deny   # change this file
  destructive: ask            # (enforced) force-push, reset --hard, clean -f, rm -rf

planning:
  plan_first_files: 3         # write a plan when a task touches more files than this; 0 = always
  plan_needs_approval: true   # wait for your OK before executing a plan

verification:
  run_checks_before_done: true    # `just check` must pass before work is called done
  tests_required: when_practical  # always | when_practical | never

communication:
  explanation_level: teaching # terse | normal | teaching
  ask_style: batched          # batched (numbered list) | one_at_a_time

commits:
  style: conventional         # conventional (feat:, fix:, re: ...) | free
  agent_trailer: true         # add an "Agent: <model>" trailer
  granularity: small          # small (one logical change) | per_task

docs:
  adr_threshold: non_obvious  # non_obvious | major_only | off
  update_with_code: true      # docs change in the same commit as the code

skills:                       # shared library in ~/AI_BASE/skills (list: ~/AI_BASE/skills/INDEX.md)
  use_master_library: true    # agents may read ~/AI_BASE/skills even when outside_repo is ask
  preload: none               # comma-separated skill names to read at session start, or none
  capture: propose            # off | propose (suggest a new skill, write it on your OK) | auto
  default_scope: project      # where new skills go: project (.claude/skills) | master (~/AI_BASE/skills)

knowledge:                    # shared problem-solving library in ~/AI_BASE/knowledge
  use_master_library: true    # agents may read it even when outside_repo is ask
  consult: auto               # auto (search before tasks, fixes, asking) | ask | off
  update: auto                # off | propose (ask first) | auto (write + tell; authorizes writes)
  harvest_from_projects: ask  # ask | allow (authorizes reads of other projects) | deny

context:                      # token efficiency; see AGENTS.md §9
  index_first: true           # read indexes/maps before full documents
  targeted_reads: true        # read only the section needed; cite file:line
  handoff_pointers: true      # handoffs/plans name the exact files and sections to read next

re:                           # only used when profile `re` is active
  hash_new_targets: true      # record SHA-256 in docs/re/TARGETS.md before analysis
  evidence_levels: true       # label findings confirmed / likely / hypothesis
  mirror_rea_unknowns: true   # copy REA's unknowns ledger into docs/re/UNKNOWNS.md
  export_evidence: major      # all | major | off
  prefer_signatures: auto     # auto (when the target auto-updates) | always | never
```
