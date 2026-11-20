# 0003: Zero-knowledge storage: the host sees nothing readable

- Date: 2026-11-20
- Status: accepted, amended by 0006 (encryption optional per sync target)
- Decided by: user
- Affects: Rust core crypto and storage layout; sync server

## Context

Privacy/ownership is a core principle: even a hosted sync service must be unable to read
its customers' notes.

## Decision

All data is encrypted client-side before it leaves the device: note contents **and** file
and folder names and the directory structure. The host stores only opaque encrypted blobs
inside each user's directory. Only the user's devices hold the keys.

## Alternatives considered

- Encrypt contents only and leave names in the clear: simpler, but leaks metadata. Rejected by the user.

## Consequences

The server cannot index, search or dedupe content. Key distribution to new devices and key
loss/recovery must be designed carefully (open question in `docs/PROJECT.md`). Use
well-reviewed crypto primitives and libraries; never invent crypto.
