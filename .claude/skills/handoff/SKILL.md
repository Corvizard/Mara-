---
name: handoff
description: End-of-session handoff. Updates docs/STATUS.md, the active plan, and profile notes so the next agent (any model) can continue from the files alone. Use when finishing a task, stopping work, or when context is running low.
---

Follow `AGENTS.md` §5 (End of session). Also:

- `docs/STATUS.md`: update **Start here** with 1–3 exact file/section pointers, and include
  a **Pointers** line in the session entry (per `context.handoff_pointers`).
- Profile `re`: update `docs/re/FINDINGS.md` and `docs/re/UNKNOWNS.md`, export evidence for
  major findings to `re/evidence/`, and commit new scripts in `re/scripts/`.
- If you solved a non-obvious problem, add a knowledge-base entry per `knowledge.update`
  (AGENTS.md §8) before you forget the evidence.
- Use the `handoff` settings in `AGENT_SETTINGS.md` (entry detail, log length, summary).
