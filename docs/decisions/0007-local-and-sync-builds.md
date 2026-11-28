# 0007: Separate local-only and sync builds from one codebase

- Date: 2026-11-20
- Status: accepted
- Decided by: user (separate packages), agent (mechanism)
- Affects: Cargo features, packaging, CI release matrix

## Context

Users should not download or run code they won't use. A purely local user needs no
networking, auth, or sync hardening.

## Decision

One codebase, Cargo feature flags, three artifacts:

| Artifact | Contents |
|----------|----------|
| `mara` (core app) | Canvas, file format, saving and loading. **No network, auth or crypto code compiled in.** |
| `mara-sync` (client) | Local build + `sync` feature: network client, auth, encryption (ADR 0006) |
| `mara-server` | Self-hostable sync server, separate binary |

Both clients use the same on-disk format, so moving from local to sync means installing
the sync build. Notes carry over without conversion.

## Alternatives considered

- One app with every feature: ships unused network code to local users.
- One app plus a sync plugin downloaded at runtime: runtime code download adds attack surface and complexity.
- Two separate codebases: duplicated work, and the two would drift apart.

## Consequences

- The local build provably has no networking, which is a privacy property worth advertising.
- Every feature must compile with and without `sync`; CI builds both variants.
- Keep sync-only code behind `#[cfg(feature = "sync")]` in clearly separated modules.
- **Android: two packages** (user decision, 2026-11-20): `org.mara.app` (mara) and
  `org.mara.sync` (mara-sync) ship as separate apps. Tauri generates one Android project per
  app ID (`app/src-tauri/gen/android`), so the mara-sync Android build needs its own
  generated project. Each Android app has its own private storage, so moving notes from
  one to the other needs export/import (or sync itself). Done 2026-11-28 (plan 0009):
  `gen/android-sync`, `just apk-sync`. The release mara APK drops `INTERNET`, so on Android
  the OS itself enforces "no networking". Release mara-sync allows `http://` for home
  servers.
- `yrs` stays in `mara`: the Yjs document *is* the on-disk format. File compatibility between
  all builds outweighs trimming it from the local build (user decision, 2026-11-20).
