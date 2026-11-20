# 0001: Tauri 2 app with a shared Rust core

- Date: 2026-11-20
- Status: accepted; scope of the core narrowed by 0007 (crypto and sync live in the `sync` feature, not the `mara` core)
- Decided by: user, on agent proposal
- Affects: whole codebase layout; build tooling

## Context

First-milestone platforms are Linux, Windows and Android. Crypto, sync and the file format
must behave identically everywhere and are the parts most worth auditing.

## Decision

Tauri 2 (desktop + Android) with a web UI, over a Rust core library that owns the file
format, encryption and sync. The UI never handles keys or plaintext storage directly.

## Alternatives considered

- Flutter: single Dart codebase, but crypto/sync would live in Dart or need FFI anyway.
- Electron + Capacitor: TypeScript everywhere, but heavy, which conflicts with the efficiency principle.

## Consequences

One audited core shared by every client and usable by the sync server. Android builds need
the Tauri mobile toolchain (Android SDK/NDK).
