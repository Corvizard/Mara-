# 0016: Distribution: draft GitHub releases from CI; unsigned desktop, release-keyed Android

- Date: 2026-11-29
- Status: proposed (the agent's recommendations from plan 0013, adopted while the user asked
  for unattended work; the user confirms or overrides)
- Decided by: agent, pending user approval (plan 0013 "Risks and open questions")
- Affects: `.github/workflows/release.yml`, `app/src-tauri/tauri.conf.json` `bundle`,
  `scripts/sign-apk.sh`, `justfile` (`version`, `android-release-key`). Builds: mara,
  mara-sync, mara-server.

## Context

Releases (betas now, 1.0 later) need installable files for Linux, Windows and Android, and a server binary,
built the same way every time and verifiable by users.

## Decision

- **One version source:** the workspace `Cargo.toml`; `just version X.Y.Z`.
- **A `v*` tag builds everything in CI** and makes a **draft** GitHub release on
  `Corvizard/Mara-` with `SHA256SUMS.txt`. A person publishes it; CI never does.
- **Linux:** AppImage, `.deb` and `.rpm`. The AppImage is ~100 MB (it carries WebKitGTK),
  the packages ~3 MB. Flatpak later.
- **Windows:** NSIS installer, per-user, **unsigned** for now (SmartScreen warns).
- **Android:** arm64 APKs signed with a **release key the user creates and keeps**
  (`just android-release-key`); CI gets it as repository secrets and skips Android without
  them. Signing is done after the build (`scripts/sign-apk.sh`, zipalign + apksigner), so
  the git-ignored generated Gradle projects stay untouched.
- **Server:** a binary tarball (binary, LICENSE, SELF_HOSTING.md). No container image yet.

## Alternatives considered

- Code-signing certificate for Windows: costs money each year; wait for user demand.
- Signing in Gradle (`signingConfigs`): would mean patching the generated projects in
  `scripts/android-variant.sh`; post-build signing is simpler and works the same locally.
- Container image for the server: more to maintain; the binary has no runtime dependencies.
- Auto-published releases: one bad tag would ship to users; a draft costs one click.

## Consequences

- Losing the Android release key means users must uninstall (and lose app data unless
  synced or exported) to update. The user must keep a backup.
- Windows users see an "unknown publisher" warning until the installer is signed.
- The second desktop build in a run clears `bundle/appimage/`; CI collects each app's
  files right after its build.
