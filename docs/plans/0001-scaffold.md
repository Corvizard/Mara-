# Plan: Scaffold the workspace for mara, mara-sync and mara-server

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-20
- builds: all three (structure only; no features yet)

## Goal

An empty but buildable workspace where `mara` (local core app), `mara-sync` (core + sync)
and `mara-server` each have a home. The boundary between them is enforced by the build,
not by convention. Ends with a blank Tauri window on Linux and passing checks.

## Context and constraints

- ADR 0001 (Tauri 2 + Rust), 0005 (yrs is the file format), 0007 (three builds, `mara`
  carries no network/auth/crypto code).
- Principles: minimal, no over-engineering. The scaffold adds only what step 1 of real
  work needs.
- Toolchain found: rustc/cargo 1.100 (Arch package), Node 24, npm 11, webkit2gtk-4.1,
  JDK 17, Android SDK (platform 36). **Missing:** Android NDK, Rust Android targets
  (needs `rustup`; Arch's `rust` package can't add targets), Tauri CLI.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Build split | `docs/decisions/0007-local-and-sync-builds.md` | Which code goes where |
| File format | `docs/decisions/0005-crdt-yrs.md` | Core's one real dependency |
| Reuse | `/mnt/GIGAHDD/Projects/cavnit/client/src/controller/{canvas,ink}.js`, `shared/schema.js` | Canvas UI starting point (later plan) |

## Approach

Cargo workspace with the boundary expressed as **crates**, not just `#[cfg]`. A crate that
isn't a dependency is not compiled in at all, which is easy to verify with `cargo tree`.

```
crates/
  mara-core/     # file format (yrs) + save/load. No network, no crypto. Used by every build.
  mara-sync/     # sync client, auth, encryption. Depends on mara-core. Stub for now.
  mara-server/   # self-hosted server binary. Depends on mara-core (format). Stub for now.
app/             # Tauri 2 app = the `mara` / `mara-sync` client
  src-tauri/     # Rust side; optional dep on mara-sync behind feature `sync`
  src/           # UI: plain TypeScript + Vite, no UI framework
  tauri.conf.json        # product "Mara", id e.g. org.mara.app
  tauri.sync.conf.json   # overlay: product "Mara Sync", separate id, merged with --config
```

- **UI without a framework:** the canvas is hand-drawn DOM/SVG anyway (cavnit proves the
  approach in about 2.6k lines of vanilla JS). A framework would be weight with no payoff.
  Revisit only if UI complexity demands it.
- **Two client artifacts:** `cargo tauri build` for `mara`; `cargo tauri build --features
  sync --config tauri.sync.conf.json` for `mara-sync`. Separate app IDs, so both can be
  installed side by side.
- **Dependencies to approve (only these now):** `tauri` 2 + `tauri-build`, `yrs`, `serde`
  (Tauri requires it); npm: `vite`, `typescript`, `@tauri-apps/api`, `@tauri-apps/cli`.
  Latest stable at scaffold time. Nothing for sync/server until their own plans.

## Steps

- [x] 1. Root `Cargo.toml` workspace, `rust-toolchain.toml` (stable), `.gitignore` additions (`target/`, `node_modules/`, `dist/`).
- [x] 2. `crates/mara-core`: `Note` wrapper over a `yrs::Doc`; `save(path)`/`load(path)` as a Yjs update file; round-trip test.
- [x] 3. `crates/mara-sync`, `crates/mara-server`: compile-only stubs with a one-line doc of their purpose.
- [x] 4. `app/`: Tauri 2 project (vanilla-ts), feature `sync = ["dep:mara-sync"]`, sync config overlay.
- [x] 5. `justfile`: real `setup`, `build` (both clients), `build-server`, `test`, `lint` (fmt + clippy, both feature sets), `run`, `run-sync`.
- [x] 6. CI (`.github/workflows/ci.yml`): Rust + Node + webkit deps; `just check`.
- [x] 7. Update `AGENTS.md` §1, `docs/ARCHITECTURE.md` paths, `docs/STATUS.md`.

## Verification

- `just check` passes: fmt, clippy, tests for core, both feature sets.
- **Boundary check:** `cargo tree -p mara-app` (no `sync`) contains no `mara-sync` and no
  network or crypto crates (`tokio`/`reqwest`/`hyper`/`argon2`/`chacha20poly1305`). Added as
  a `just` recipe and run in CI so it can't regress.
- `mara-core` save → load round-trip test.
- `just run` opens a blank window on Linux (*run_target* is on ask, so with your OK).
- Release binary size of `mara` recorded in STATUS.md as a baseline.

## Risks and open questions

- **Android is not in this plan.** It needs `rustup` (alongside or instead of Arch's
  `rust`), Android Rust targets and the NDK. That's your machine setup, so I'll list the
  exact commands when we get there; `cargo tauri android init` follows.
- Windows builds: CI-only for now (no Windows machine assumed). Add a Windows CI job later?
- App identifier (`org.mara.app` placeholder): pick a real reverse-domain ID before first release.
- Tauri CLI: install via npm devDependency (no global install).

## Log

- 2026-11-20: drafted.
- 2026-11-20: executed. Deviations: no `serde` or `@tauri-apps/api` yet (nothing uses them); `mara-core` not yet a dependency of app/sync/server (Rust 1.100 warns on unused deps; add with first real use). `tokio` is unavoidable (Tauri runtime), so the boundary check forbids tokio's `net` feature instead of tokio itself. Generator extras removed: opener plugin, `serde_json`, demo command/assets; CSP enabled. `mara` release binary: 5.4 MB (no yrs linked yet). rustup exists at `~/.cargo/bin` (not on PATH).
- 2026-11-20: verified `just run` opens a blank "Mara" window on KDE Plasma (Wayland); dev binary is `mara-app` (mainBinaryName applies to release builds). Only output: a GTK warning about the user's `~/.config/gtk-3.0/settings.ini`, unrelated.
