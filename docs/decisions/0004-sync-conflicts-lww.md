# 0004: v1 sync conflicts: per-element last-write-wins + conflict copies

- Date: 2026-11-20
- Status: superseded by 0005
- Decided by: user, on agent proposal
- Affects: Rust core sync and file format

## Context

Offline edits on two devices can collide. The no-over-engineering principle argues against
CRDTs before collaboration is actually built.

## Decision

Track changes per canvas element. Last write wins per element; when the same element was
changed on both devices since the last sync, keep both versions (conflict copy) instead of
dropping one.

## Alternatives considered

- CRDTs now: needed for real-time collaboration, but heavy for single-user sync. Deferred.
- Whole-file last-write-wins: loses data too easily.

## Consequences

Elements need stable IDs and per-element versions/timestamps. The format should not
preclude moving to a CRDT when collaboration is built.
