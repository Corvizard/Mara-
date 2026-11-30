# Plan: release packaging (Linux, Windows; CI release job)

- status: in-progress
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-29

## Goal

Roadmap item 4 (STATUS "Next up"), toward the first releases (betas of mara; 1.0 once sync is finished, user 2026-11-30). A tagged commit produces
installable builds of **mara** and **mara-sync** for Linux and Windows, plus the Android
APKs and the **mara-server** binary, attached to a **draft** GitHub release that the user
reviews and publishes.

## Context and constraints

- Builds: all three (ADR 0007). Packaging only; no app code changes, except where a
  bundle needs metadata (version, names, file associations: none planned).
- `mara` has no network code (`just boundary`). So **no auto-updater in `mara`**; the
  Tauri updater plugin would add HTTP. Updates are manual downloads. (mara-sync could get
  one later; not in this plan.)
- `just build` already runs `tauri build` for both apps; `bundle.targets` is `all`.
  CI (`.github/workflows/ci.yml`) runs `just check` on Ubuntu only.
- Versions live in three places today: workspace `Cargo.toml`, `tauri.conf.json`
  (`0.1.0`) and `app/package.json`. Tauri 2 takes the Cargo version when `tauri.conf.json`
  has no `version`, so dropping that key leaves one source for the apps.
- Windows can be **built** in CI (`windows-latest`) without the user's machine; whether it
  **runs** well is roadmap item 5.
- Publishing a release is outward-facing: CI makes a draft only; the user publishes.

## Prior art

- KB: no match (`just kb-search tauri bundle appimage release`, `github actions release
  windows tauri`). `tauri-2-apps.md:80-100` covers the two Android packages.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Bundles | `app/src-tauri/tauri.conf.json` `bundle`, `tauri.sync.conf.json` | Targets, names, metadata |
| Recipes | `justfile` (`build`, `build-server`, `apk-*`) | One entry point per artifact |
| CI | `.github/workflows/ci.yml`, new `release.yml` | The release job |
| Android | `scripts/android-variant.sh`, `docs/dev/ANDROID.md` | Release signing |
| Docs | `README.md`, `docs/SELF_HOSTING.md` | Install instructions |

## Approach

- **Linux:** AppImage, `.deb` and `.rpm` from `tauri build` (no extra tooling). Flatpak
  later (Flathub has its own review). The `mara` and `mara-sync` packages install side by
  side and share the notes folder, as today.
- **Windows:** NSIS `.exe` installer, per-user (no admin prompt); MSI is skipped unless
  asked. **Unsigned** at first: SmartScreen warns on first run (question 2).
- **Server:** `mara-server` as a static-ish Linux x86_64 binary (`.tar.gz`) with
  `SELF_HOSTING.md`. A container image is a separate question (question 4).
- **Android:** the two release APKs, signed with a release key held as CI secrets
  (question 3).
- **CI `release.yml`:** on a `v*` tag: jobs for Linux (Ubuntu 22.04, for an older glibc
  so the AppImage runs on more distros), Windows, Android and the server; each runs the
  same `just` recipe a person would; one job makes the draft release with all files and
  SHA-256 sums.
- **Version:** one source (workspace `Cargo.toml`); `just version X.Y.Z` bumps Cargo and
  `package.json` together.

## Steps

- [x] 1. Version: one source; `just version`; remove `version` from `tauri.conf.json`.
- [x] 2. Bundle metadata: names, description, publisher, license, Linux categories,
      Windows NSIS per-user; `just build` produces AppImage/deb/rpm locally. Measure sizes.
- [x] 3. `release.yml`: Linux, Windows, server jobs, draft release with checksums. Test on
      a `v0.x` tag in a fork-safe way (draft only; the user decides on publishing).
- [x] 4. Android release signing in CI (if question 3 says so).
- [x] 5. Docs: README install section, SELF_HOSTING download link, ADR for the
      distribution choices.
- [ ] 6. First run: the user pushes and tags; fix what CI finds; the user creates the
      release key and secrets. (Steps 3–4 are written but have never run.)

## Verification

Local: `just build` makes the Linux bundles; install the `.deb` and the AppImage on this
machine and open a note in each. CI: the release workflow goes green on a test tag and the
draft lists every file. Windows installer: built and listed; it can only be run on the
user's Windows machine (item 5).

## Risks and open questions

1. **Linux formats:** AppImage + `.deb` + `.rpm` (free with Tauri) now, Flatpak later?
   *Measured (step 2):* `.deb`/`.rpm` 2.85 MB (mara), 3.9 MB (mara-sync); **AppImage
   ~102 MB**, because it bundles WebKitGTK and GStreamer. It is the only one that runs on
   any distro without installing. *Recommended: ship all three, label the AppImage as
   the large "runs anywhere" option.*
2. **Windows signing:** ship unsigned (SmartScreen "unknown publisher" warning), or buy a
   code-signing certificate / use a signing service? *Recommended: unsigned for the betas,
   revisit if users hit it.*
3. **Android release key:** create a release keystore now? It lives with you; CI gets it
   as encrypted GitHub secrets. Losing it means users must uninstall to update.
   *Recommended: yes, you keep a backup.*
4. **Server packaging:** binary tarball only, or also a container image (GHCR)?
   *Recommended: binary only for now.*
5. **Releases on GitHub** (`Corvizard/Mara-`), created as drafts by CI with the default
   `GITHUB_TOKEN`. OK?

## Log

- 2026-11-29: drafted after plan 0012; waiting for the user's answers and approval.
- 2026-11-29: steps 1–2 done ahead of approval (local, reversible, independent of the
  questions; the user's goal is 1.0 and they asked to continue unattended). Version now
  only in the workspace `Cargo.toml`; `just version`. Bundle metadata, targets
  `appimage, deb, rpm, nsis`, NSIS per-user. `just build` checked: both `.deb`s install
  side by side (packages `mara` and `mara-sync`, no shared files); the Mara Sync
  AppImage launches (isolated `XDG_DATA_HOME`). Gotcha: the second build clears
  `bundle/appimage/`, so CI must collect each app's files before the next build.
  Steps 3–5 wait for the answers.
- 2026-11-29: step 3 written, **not run**: `.github/workflows/release.yml` (tag `v*` or
  manual run; Linux on ubuntu-22.04, Windows NSIS unsigned, server tarball; draft
  release with `SHA256SUMS.txt` only on tags). YAML parses; running it needs a push,
  which is the user's call. First run is also the first Windows *compile* of the apps.
- 2026-11-29: cross type-check (`cargo check`, rustup toolchain in `~/.cargo/bin`, `CARGO_TARGET_DIR=target/xcheck`): mara, mara-sync and mara-server pass for `x86_64-pc-windows-gnu`; mara-sync passes for `aarch64-linux-android` (includes the `/system/fonts` path; needs the NDK clang on PATH and `CC_aarch64_linux_android=aarch64-linux-android24-clang`). Type-checking only: no link, no run.
- 2026-11-29 (after a power cut; the user said "continue unattended" again): took that as
  approval with the recommended answers to all five questions (recorded in ADR 0016 as
  *proposed*; the user can override). Step 4: `scripts/sign-apk.sh` (zipalign +
  apksigner, passwords from env; debug key fallback), `just android-release-key` (the user
  runs it; the agent made no real key), `apk-test`/`apk-sync` now use the script, and an
  `android` job in `release.yml` that runs only when the `ANDROID_KEYSTORE_B64` secret
  exists. Checked locally: the script signs an existing unsigned APK with the debug key and
  with a throwaway test key (`apksigner verify` passes). The CI job has not run. Step 5:
  ADR 0016, SELF_HOSTING download, README Android line. Left: step 6.
- 2026-11-29: step 6, first run. The user approved the push; `just version 0.2.0`, tag
  `v0.2.0`. `release.yml` run 46300765799 passed first time (20 min; Windows 19.6 min,
  Linux 12.5 min; Android skipped: no key secret yet). Draft release `v0.2.0` has 9 files +
  `SHA256SUMS.txt` (AppImage ~81 MB, deb/rpm ~3–4 MB, NSIS 2.5/3.4 MB, server 0.66 MB).
  Checked locally: sums match; the CI-built Mara AppImage starts (isolated
  `XDG_DATA_HOME`); the server binary runs. **First Windows compile and link succeeded**;
  the installers have not been run on Windows. Annotations: actions `@v4` run on
  Node 20 (deprecated, forced to Node 24): harmless now, bump later. Left: Android key +
  secrets (user), Windows install test (user).
- 2026-11-29: the user installed the `v0.2.0` Windows build: "Tested windows app, works
  beautifully."
