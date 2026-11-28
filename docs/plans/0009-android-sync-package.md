# Plan: mara-sync Android package (`org.mara.sync`)

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-27

## Goal

1. A test APK of **mara-sync** for phones (`org.mara.sync`, ADR 0007). It installs next to
   **mara** as a separate app and can connect to a self-hosted server, `http://` home
   servers included.
2. The **mara** APK drops the `INTERNET` permission in release builds, so Android itself
   enforces ADR 0007's "no networking".

Both packages build from the one codebase with `just` recipes.

## Context and constraints

- Builds: **mara-sync** gets its Android package. **mara** gets only the manifest change
  (goal 2), in its own commit.
- Tauri generates one Android project per identifier in `app/src-tauri/gen/android`
  (git-ignored). The CLI refuses to build when the identifier doesn't match ("…delete the
  `gen/android` folder and run `tauri android init`…", seen in the CLI binary 2026-11-27).
  So two packages need two generated projects.
- TLS needs no Android setup: `ureq` uses bundled Mozilla roots (`webpki-roots`) with
  `ring` (Cargo.lock), not the platform verifier.
- The generated project sets `usesCleartextTraffic` to false for release builds and true for
  debug builds (`gen/android/app/build.gradle.kts`, `manifestPlaceholders`). Its manifest
  asks for `INTERNET`.
- Generated projects are regenerated, not committed. So every change to them (cleartext,
  permissions) is made by a recipe that can be re-run, never by hand.
- Each Android app has its own sandbox: notes don't carry over between mara and mara-sync on
  a phone (ADR 0007; KB `tauri-2-apps.md:40-49`). Sync carries them; export/import is out of
  scope.
- No new dependencies.

## Prior art

- KB `tauri-2-apps.md:40-49` (per-identifier data dirs; Android sandboxes). No entry on
  building two Android identifiers.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Recipes | `justfile` (`apk-test`) | Pattern for build, align and sign |
| Config | `app/src-tauri/tauri.sync.conf.json` | Identifier and name of mara-sync |
| Android | `docs/dev/ANDROID.md` | Setup, emulator, adb testing |
| Sync UI | `app/src/sync/panel.ts` | What to drive on the emulator |

## Approach

- **Second generated project.** Test first whether the CLI reads
  `TAURI_ANDROID_PROJECT_PATH` (the name appears in the binary; *hypothesis* only). If it
  does, keep `gen/android-sync` beside `gen/android` and point the variable at it.
  Otherwise a small script `scripts/android-variant.sh` swaps folders by rename, with a trap
  that always restores `gen/android`.
- **Recipes:**
  - `just android-init-sync` generates `gen/android-sync` once (`tauri android init
    --config src-tauri/tauri.sync.conf.json`), then sets the release `usesCleartextTraffic`
    to true.
  - `just apk-sync` builds with `--features sync --config …` and aligns and signs the APK
    like `apk-test`, giving `target/mara-sync-test-arm64.apk`.
- **http:// in mara-sync (user decision, 2026-11-27):** allowed in release, matching
  desktop. The panel warns before sending a login over `http://` outside private ranges, and
  encrypted accounts keep note contents end-to-end encrypted. Android can't limit cleartext
  to IP ranges (network security config matches domains or exact IPs only), so it's
  app-wide.
- **No INTERNET in mara (user decision, 2026-11-27):** the mara release manifest removes
  the permission (`tools:node="remove"`, through a placeholder or a release-only manifest).
  Debug builds keep it for the dev server. This is applied by a recipe step after
  `tauri android init`, since the generated project isn't committed.

## Steps

- [x] 1. Probe `TAURI_ANDROID_PROJECT_PATH`; record the result in the Log.
- [x] 2. `justfile` (+ `scripts/android-variant.sh` if needed): `android-init-sync`,
      `apk-sync`, and a debug x86_64 variant for the emulator.
- [x] 3. mara-sync: release cleartext on (in `android-init-sync`).
- [x] 4. Emulator check (AVD `duels_alpha`, debug x86_64):
      - both apps installed side by side;
      - mara-sync connects to a `mara-server` on the host (`http://10.0.2.2:8787`),
        encrypted;
      - a note made on the desktop appears on the phone, and an edit on the phone comes
        back;
      - no plaintext in the server's data folder.
- [x] 5. mara: remove `INTERNET` from release builds (recipe step plus `apk-test`). Check
      with `aapt dump permissions` on the release APK, and that the app still starts and
      saves on the emulator. Separate commit (build: mara).
- [x] 6. Build the arm64 test APKs. Docs: ANDROID.md (two packages, recipes), ADR 0007
      consequence note, SELF_HOSTING §5 (phone), STATUS.

## Verification

- `just check` passes (the desktop builds are unchanged).
- The emulator run in step 4, with screenshots and the plaintext scan.
- `aapt dump permissions` on both release APKs: mara has no INTERNET; mara-sync has it.
- Your phone test of the arm64 APKs.

## Risks and open questions

- If the env-var probe fails, the rename swap stays a workaround. An interrupted build
  leaves the folders swapped until the trap runs (it handles errors and Ctrl+C).
- A home `http://` server sees the login key in transit on the LAN. That's accepted, as on
  desktop.
- Removing INTERNET might break something in a release webview that we don't expect
  (*hypothesis*: nothing, since assets come from `tauri://localhost`). Step 5 checks this on
  the emulator before the change is kept.

## Log

- 2026-11-27: drafted with the user's choices (http:// allowed in mara-sync; INTERNET
  removed from release mara). Waiting for approval (`planning.plan_needs_approval`).
- 2026-11-28: approved ("go"). Step 1: `TAURI_ANDROID_PROJECT_PATH` is **not** read by
  `tauri android init`, which wrote into `gen/android` (mara's project was moved aside
  first, so nothing was lost). Hence `scripts/android-variant.sh` (swap by rename plus
  trap). The mara INTERNET removal is in the same script and commit as mara-sync (one
  prepare step), not a separate commit as planned. Emulator (debug x86_64 mara-sync, driven
  over adb-forwarded DevTools with raw CDP):
  - connected to `http://10.0.2.2:8787`, encrypted;
  - phone note → desktop, and a desktop edit appeared live in the note open on the phone;
  - no note text in the server's file names or contents.
  Release arm64 APKs on the emulator (translation):
  - mara has no INTERNET (aapt and dumpsys); a typed note survived a force-stop and
    relaunch; no network errors in logcat;
  - mara-sync (`usesCleartextTraffic` true) synced the desktop's next edit over http by
    itself on launch.
  **Bug found and fixed** (`a4552b4`): the title input pushed the header buttons off a
  phone screen (Sync at 477 px of 412; mara's Page at 417 of 400). `min-width: 0`; a phone UI
  check now fails without it. Phone test of both APKs pending.
