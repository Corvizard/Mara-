# 0005: Note documents are Yjs CRDTs (yrs in the Rust core)

- Date: 2026-11-20
- Status: accepted
- Decided by: agent, at user's discretion
- Affects: Rust core file format and sync; supersedes 0004

## Context

ADR 0004 chose per-element last-write-wins plus conflict copies to avoid CRDT complexity.
That still requires custom code: per-element versions, conflict detection, and copy
handling, and it all gets thrown away once collaboration is built. The sibling project
cavnit already runs on Yjs, so the model is proven in this user's work, and `yrs` is the
maintained Rust port with a wire format compatible with Yjs.

## Decision

Each note is a Yjs document, owned by `yrs` in the Rust core. Devices exchange Yjs updates,
which are **encrypted client-side** before upload (ADR 0003), so the host stores and relays
only opaque blobs. Clients periodically compact updates into an encrypted snapshot.

## Alternatives considered

- Per-element LWW + conflict copies (0004): less library, more custom logic, and a dead end for collaboration.
- Automerge: comparable, but the Yjs model is already proven in cavnit.

## Consequences

- Offline edits on several devices merge automatically; collaboration becomes mostly a
  key-sharing and transport problem, not a data-model rewrite.
- The server can't merge or compact (it sees ciphertext), so compaction is client-side.
- `yrs` is a dependency to add (on *ask*) when the core is scaffolded.
- Concurrent edits to the same property still resolve deterministically (one value wins),
  without conflict copies; revisit if users lose edits in practice.
