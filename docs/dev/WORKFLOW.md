# Development workflow

Applies to software work in this repo. Read it together with `AGENTS.md`.

## Loop

1. **Understand:** read the relevant code and tests first. Reproduce a bug before fixing it.
2. **Tests** per `verification.tests_required`: write or adjust a failing test, then make it pass.
3. **Verify:** if `verification.run_checks_before_done` is true, `just check` passes before
   work is called done. If a check was already
   failing before you started, say so; don't hide it or "fix" it by weakening the test.
4. **Document:** update docs in the same change.

## Real webview (desktop)

Playwright tests a stand-in; platform changes also need the real WebKitGTK webview. Arch
has no WebKitWebDriver and Wayland has no input tool here, so drive the page through
WebKitGTK's remote inspector instead (debug builds only):

```bash
MARA_DATA_DIR=/tmp/mara-a WEBKIT_INSPECTOR_HTTP_SERVER=127.0.0.1:9222 just run-sync
node scripts/dev/wk-eval.mjs 9222 'document.getElementById("sync-button").textContent'
```

To see the page, `node scripts/dev/wk-eval.mjs 9222 --shot /path/out.png` saves a picture
of the page itself (WebKit's `Page.snapshotRect`; no screen capture, so no other windows).
In the Vite dev app, import the app's live modules by the URL it loaded (with `?t=` after
an edit), not a bare `/src/x.ts` (KB: `tauri-2-apps.md`, "Vite dev + inspector eval").

Set input values, dispatch `input` events and call `.click()` from the expression. Calls go
through the real Tauri IPC. A second instance can run the built binary
(`target/debug/mara-app`) with its own `MARA_DATA_DIR` and inspector port; it uses the same
Vite dev server. Plan 0008's Log shows a full two-device run.

## Code

- Follow existing patterns and the formatter. No drive-by refactors inside feature commits.
- Handle errors, or propagate them with context. Never swallow them silently.
- No dead code, commented-out blocks, or TODOs without an entry in `docs/STATUS.md`.
- Doc comments explain contracts and *why*, not what the next line does.
- Dependencies: per `autonomy.add_dependencies`. Prefer the standard library. Commit
  lockfiles.

## Git

- One branch per task: `feat/<slug>`, `fix/<slug>`. When agents work in parallel, give each
  one its own `git worktree`.
- Never rewrite published history.

## Release builds (plan 0013)

- The version lives once, in the workspace `Cargo.toml` (the Tauri apps read it there);
  `just version X.Y.Z` sets it and `app/package.json` together.
- `just build` makes `.deb`, `.rpm` and AppImage for both apps in
  `target/release/bundle/`. The second (mara-sync) build **clears `appimage/`**, so copy
  the mara AppImage out first if you need it. The AppImage is ~100 MB (it carries
  WebKitGTK); the `.deb` is ~3 MB.
- Smoke-test a release build without touching your notes: release builds ignore
  `MARA_DATA_DIR`, so run it with `XDG_DATA_HOME=<scratch dir>`.
- **Publishing a release:** push a tag `vX.Y.Z` (after `just version X.Y.Z` and a
  commit). `.github/workflows/release.yml` builds everything and makes a **draft**
  release; check it, then publish it on GitHub.
- **Android release key** (once): `just android-release-key` makes
  `~/.android/mara-release.jks` (it asks for the passwords). Keep it and a backup safe:
  without it, an update can't replace the installed app. For CI, add four repository
  secrets (Settings → Secrets and variables → Actions): `ANDROID_KEYSTORE_B64`
  (`base64 -w0 ~/.android/mara-release.jks`), `ANDROID_KEYSTORE_PASS`, `ANDROID_KEY_PASS`,
  `ANDROID_KEY_ALIAS` (`mara`). Without them the Android job is skipped. Locally,
  `scripts/sign-apk.sh` signs with that key when `MARA_KEYSTORE`, `MARA_KEY_ALIAS`,
  `MARA_KEYSTORE_PASS` and `MARA_KEY_PASS` are set, otherwise with the debug key.

## CI

- `.github/workflows/ci.yml` runs `just check`, and type-checks both Android builds
  (`android` job: `cargo check --target aarch64-linux-android`, with and without
  `--features sync`; locally see plan 0013's Log for the NDK environment); `release.yml` builds release files on a `v*` tag into a draft release (plan 0013). Keep CI and local `just check` identical, so
  "passes locally" means "passes in CI".
