# Android setup

**Status (2026-11-20): set up and working.** Steps 1–5 below are done on this machine
(NDK 30.0.16248370, all four Rust targets, env in `~/.bashrc`, `tauri android init`). A debug
APK runs on the `duels_alpha` emulator; edits made with real touch input persist across a
force-stop. The table below is what was missing before.

| Have | Missing |
|------|---------|
| Android SDK at `~/Android/Sdk` (platform 36, build-tools 36, platform-tools, emulator) | **Android NDK** |
| JDK 17 | **Rust Android targets** (need `rustup`) |
| Emulator image + AVD `duels_alpha` (Android 36, x86_64) | Environment variables |
| `rustup` 1.29 at `~/.cargo/bin` (stable 1.100 toolchain) | `~/.cargo/bin` on `PATH` (Arch's `/usr/bin/cargo` is used now) |

## 1. Use rustup's Rust instead of Arch's

Arch's `rust` package can't add cross-compile targets. rustup is already installed with the
same Rust version (1.100), so putting it first on `PATH` changes nothing else:

```bash
# ~/.bashrc (or your shell's equivalent)
export PATH="$HOME/.cargo/bin:$PATH"
```

Optionally remove Arch's `rust` package afterwards (`sudo pacman -R rust`) so only one Rust
is installed. Not required.

## 2. Rust Android targets

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
```

(`aarch64` = most phones; `x86_64` = the emulator.)

## 3. NDK

```bash
~/Android/Sdk/cmdline-tools/latest/bin/sdkmanager --list | grep "ndk;"     # pick the newest stable
~/Android/Sdk/cmdline-tools/latest/bin/sdkmanager --install "ndk;<version>"
```

## 4. Environment

```bash
export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/<version>"
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk   # check: archlinux-java status
```

## 5. Generate the Android project (one time, in the repo)

```bash
cd app && npx tauri android init
```

This creates `app/src-tauri/gen/android/` (git-ignored; regenerated as needed).

## 6. Run

```bash
cd app && npx tauri android dev          # emulator or USB-connected phone
cd app && npx tauri android build        # APK/AAB
```

Headless emulator for automated checks: `~/Android/Sdk/emulator/emulator -avd duels_alpha
-no-window -no-audio &`, then screenshots with `adb exec-out screencap -p > shot.png`.

## A test APK for a real phone

`just apk-test` → `target/mara-test-arm64.apk` (release build, ~7 MB, signed with the
debug key; `scripts/sign-apk.sh` uses the release key when `MARA_KEYSTORE` is set, see
`docs/dev/WORKFLOW.md` "Release builds"). Install by opening the file on the phone and allowing "install unknown apps".
The x86_64 emulator image runs arm64 APKs through translation, so the same file can be
smoke-tested there first.

## Two packages: mara and mara-sync (plan 0009)

| Package | App | Generated project | Phone APK | Emulator APK |
|---------|-----|-------------------|-----------|--------------|
| `org.mara.app` | Mara (local only) | `app/src-tauri/gen/android` | `just apk-test` | `cd app && npx tauri android build --debug --apk --target x86_64` |
| `org.mara.sync` | Mara Sync | `app/src-tauri/gen/android-sync` | `just apk-sync` → `target/mara-sync-test-arm64.apk` | `just apk-sync-emu` |

- Tauri builds only from `gen/android`, and the CLI refuses a project made for another
  identifier. `scripts/android-variant.sh` therefore swaps `gen/android-sync` in by rename
  for mara-sync builds, and a trap always swaps it back. `TAURI_ANDROID_PROJECT_PATH` is
  *not* read by `tauri android init` (tested 2026-11-28).
- `just android-prepare` creates both projects if missing and patches them (they're
  git-ignored, so never edit them by hand):
  - **mara:** a release-only manifest removes `INTERNET`, so Android enforces the local
    build's "no network" promise (ADR 0007). Debug builds keep it for the dev server.
  - **mara-sync:** release builds allow `http://`, so phones can reach a home server
    (user decision, 2026-11-27).
- If a build is killed hard (SIGKILL), `gen/android-mara-parked` stays behind. The script
  refuses to run and prints the two `mv` commands that restore it.
- Both apps install side by side, each with its own sandbox: notes don't move between them
  on a phone, except through sync.
- **Driving the webview on the emulator:** debug builds expose DevTools. Run `adb forward
  tcp:9333 localabstract:webview_devtools_remote_<pid>` (pid from `adb shell pidof
  org.mara.sync`), then send raw CDP (`Runtime.evaluate` with `awaitPromise`) to the page
  target from `http://127.0.0.1:9333/json`. Playwright's `connectOverCDP` fails on Android
  WebView ("Browser context management is not supported"). The emulator reaches the
  host's `127.0.0.1` as `10.0.2.2`.

## Testing with real touch input (no hands needed)

```bash
A=~/Android/Sdk/platform-tools/adb
$A install -r app/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
$A shell monkey -p org.mara.app -c android.intent.category.LAUNCHER 1
$A shell "input tap 540 900 & sleep 0.12; input tap 540 900"   # double-tap: new text box
$A shell input text "hello"; $A shell input keyevent 111         # type, then Escape (closes keyboard)
$A exec-out run-as org.mara.app cat mara/notes/<id>.mara > note.mara   # inspect the saved file
```

Close the on-screen keyboard (Escape) before tapping elsewhere, or taps land on keys.

## Mara-specific notes

- **Microphone:** both packages declare `RECORD_AUDIO` (patched in by `scripts/android-variant.sh`); Android asks at the first recording. On the emulator grant it with `adb shell pm grant org.mara.sync android.permission.RECORD_AUDIO` (with `-no-audio` it records silence).

- **Local network (Android 17, target SDK 37):** without `ACCESS_LOCAL_NETWORK` granted,
  connections to the home network time out silently (60 s, "timeout: global"). Mara Sync
  declares it through its plugin `app/src-tauri/plugins/nearby` (merged into the sync APK
  only) and asks before connecting to a private, link-local or `.local` server and when
  the sync loop starts (`sync.rs` `is_local_server`, `allow_network`); "Sync now" asks
  again. Android 16 and older: implied, no dialog. The emulator's own network is
  `10.0.2.x`, so test with `http://10.0.2.2:<port>`: the host's LAN address
  (`192.168.…`) is beyond the emulator's NAT and isn't "local" to it. AVD `mara_a17`
  (API 37, `system-images;android-37.0;default;x86_64`) exists for this.

- **Picked files are readable once:** Android grants short-lived access to a photo from the
  picker, so read its bytes once and work from those (`canvas.ts::addImages`).
- **IPC differs from desktop:** Android always uses Tauri's `postMessage` IPC, so byte
  payloads arrive as JSON number arrays (`notes.rs::body_bytes` handles both). Large images
  travel slower that way; consider chunking or a file-path route if it matters.

- Notes dir on Android: `app.path().data_dir()` is the app's private data dir, so
  `…/mara/notes` lives inside each app's sandbox. mara and mara-sync are separate apps
  there, so the "notes carry over" property of ADR 0007 holds only through sync on Android.
  Export/import is not built yet.
- Touch: pinch-zoom and pan are implemented with pointer events (`canvas.ts`); text boxes
  are created by double-tap. Needs tuning on a real device.
