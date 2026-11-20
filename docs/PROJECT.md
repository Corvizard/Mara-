---
intake: done 2026-11-20 by Claude Code / claude-opus-5-5
profiles: [base, dev]
---

# Project brief

> Written by an agent from the intake interview (`docs/procedures/intake.md`), in its own
> words, then confirmed by the user. Mark inferred items `(inferred)`. When a goal or
> constraint changes, edit it here and note the change in `docs/STATUS.md`.

## Summary

Mara is an open-source, local-first notes and concept-boarding app built on a freeform
canvas: text, drawings, images, calendars, documents and video can be placed anywhere, like
a blank sheet of paper rather than a fixed word-processor page. Each note file is
self-contained. Users can stay purely local, or point the app at a sync host (IP/domain)
they control. Sync can be end-to-end encrypted, so only the user can decrypt it and a
hosted provider cannot read its customers' notes. Encryption is optional and should be
invisible: keys come from the login password, with no extra steps.

## Design principles (apply to every decision)

1. **Efficiency**: fast and light on CPU, memory, battery and bandwidth.
2. **Extensible**: new canvas element types and features slot in without rewrites.
3. **Minimal and simple**: straightforward UX. Obsidian and Milanote are the reference
   points for what feels *clunky*; avoid that.
4. **No over-engineering**: build what the current milestone needs; defer the rest.
5. **Privacy and ownership**: user data belongs to the user. Zero-knowledge host.

## Goals

- Milestone: the three builds (ADR 0007), developed **in parallel**:
  - `mara`: the local-only core app, a complete standalone product (freeform canvas,
    local storage; Linux, Windows, Android). Kept minimal and unbloated.
  - `mara-sync`: core plus sync client and optional invisible encryption.
  - `mara-server`: self-hostable sync server.
- Eventual goal: fully portable on any system; real-time **collaborative** editing (stretch);
  possibly hosting-as-a-service.
- Principle: users get only the pieces they need; no bloat.

## Non-goals

- A centralized, operated sync/hosting service for now. It may come later as
  hosting-as-a-service, so the sync server design must not rule it out.
- macOS / iOS / web for the first milestone (later, not ruled out).
- Real-time multi-user collaboration in v1 (the CRDT model keeps the path open).

## Users and distribution

Public, open source. Desktop builds (Linux, Windows) and an Android APK. Self-hosters run
the sync server themselves.

## State at intake

Brand new. No code, no prior attempts.

## Constraints

- Platforms: Linux, Windows, Android first.
- Stack: Tauri 2 with a shared Rust core (crypto, sync, file format). See
  `docs/decisions/0001-tauri-rust-core.md`.
- License: AGPL-3.0 for now, to be reviewed. See `docs/decisions/0002-license-agpl.md`.
- Encryption: optional per sync target (default on). When on, everything is obscured from the
  host, including names and structure (ADR 0003). Keys derive from the login password with no
  extra user steps (ADR 0006).
- Sync and merging: each note is a Yjs CRDT (`yrs` in the Rust core); encrypted updates
  merge automatically across devices. See `docs/decisions/0005-crdt-yrs.md` (supersedes 0004).
- Packaging: local-only build (no network code), sync client build, and separate server
  (ADR 0007).
- Host layout: one directory per user containing that user's notes and sub-directories
  (encrypted, opaque to the host).
- No deadlines given.

## External resources

| What | Where | Notes |
|------|-------|-------|
| Git host | GitHub | `Corvizard/Mara-` (origin, SSH); trunk + short feature branches (default) |
| Reference apps | Obsidian (Canvas), Milanote | Examples of what *not* to feel like: clunky |
| Sibling project cavnit | `/mnt/GIGAHDD/Projects/cavnit` | Collaborative room canvas (Node + Yjs). Reuse what applies (canvas/ink UI, item schema, Yjs sync); do not port wholesale |

## Relevant knowledge

- `~/AI_BASE/knowledge/browser-canvas-apps.md`: drag/pointer pitfalls, synced-media state (from cavnit).
- `~/AI_BASE/knowledge/lan-https-certificates.md`: relevant if self-hosted sync runs on a LAN.
- `~/AI_BASE/knowledge/tauri-2-apps.md`: Android IPC byte payloads, `convertFileSrc` encoding, data dirs, file drops (from mara).
- `~/AI_BASE/knowledge/yjs-yrs-crdt.md`: undo grouping, yrs transaction deadlock, Yjs↔yrs fixture (from mara).

## Working agreement

Autonomy, planning, handoff, and communication settings live in `AGENT_SETTINGS.md`
(defaults kept at intake). Record here only what doesn't fit a setting:

- No brute-force guessing. When stuck, stop, think, and research before trying fixes.
- Review previous work before building on it; fix a poor foundation instead of stacking on it.
- Tests: strict for the crypto, sync and file-format core; lighter for UI.
- Dependencies stay on *ask*; every new one must justify itself against the minimalism principle.

## Open questions

- Canvas file format details (single file vs. bundle; how embedded media is stored).
- Key management: mechanism set in ADR 0006; still to choose Argon2id parameters, minimum
  password rules, and recovery-code UX.
- Sync server form: standalone Rust binary? Transport (HTTPS + WebSocket?)
- CI setup on GitHub (deferred until there is code).
- License review: when to revisit AGPL-3.0.
