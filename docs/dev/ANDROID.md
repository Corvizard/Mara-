# Android setup

Building Mara for Android needs three things this machine doesn't have yet. Found
2026-11-20 by inspection; nothing installed.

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

## Mara-specific notes

- Notes dir on Android: `app.path().data_dir()` is the app's private data dir, so
  `…/mara/notes` lives inside each app's sandbox. mara and mara-sync are separate apps
  there, so the "notes carry over" property of ADR 0007 needs an export/import or a shared
  storage location on Android. To be decided when Android work starts.
- Touch: pinch-zoom and pan are implemented with pointer events (`canvas.ts`); text boxes
  are created by double-tap. Needs tuning on a real device.
