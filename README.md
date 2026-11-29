# Mara

A notes app that works like a blank sheet of paper. Place text anywhere, draw, and drop in
images, documents, calendars and video on a freeform canvas.

Mara keeps your notes on your own machine. If you want them on your other devices, point
it at a sync server you run yourself, with optional end-to-end encryption that stays out
of your way. A host with encryption turned on can't read your notes.

**Status:** before 1.0. Text, ink, images, folders and sync work on Linux and Android;
Windows builds are untested. Documents, calendars and video are planned.

## Pick what you need

| Build | What it is |
|-------|------------|
| `mara` | The app: canvas, saving and loading. Fully local, no network code at all. |
| `mara-sync` | The app plus syncing between your devices, with optional encryption. |
| `mara-server` | A self-hostable sync server. |

All three use the same file format, so moving from `mara` to `mara-sync` keeps your notes as they are.

Platforms: Linux, Windows and Android first.

## Install

Downloads are on the [releases page](https://github.com/Corvizard/Mara-/releases), with
SHA-256 sums in `SHA256SUMS.txt`.

- **Linux:** `.deb` (Debian, Ubuntu) or `.rpm` (Fedora, openSUSE), about 3 MB each. The
  AppImage (about 100 MB, it carries its own web engine) runs on most distros without
  installing: make it executable and run it.
- **Windows:** the `-setup.exe` installer installs for your user only. It isn't signed
  yet, so Windows SmartScreen may warn about an unknown publisher.
- **Android:** `Mara-<version>-android-arm64.apk` (and the Mara Sync one): open it on
  the phone and allow "install unknown apps".
- **Server:** `mara-server-<version>-linux-x86_64.tar.gz`; see
  [`docs/SELF_HOSTING.md`](docs/SELF_HOSTING.md).

`mara` and `mara-sync` install side by side and share the same notes folder.

## Principles

Efficient, extensible, minimal, no over-engineering, and your data belongs to you.

## License

[AGPL-3.0-or-later](LICENSE).

## For contributors

Project brief: [`docs/PROJECT.md`](docs/PROJECT.md) · Architecture:
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) · Decisions: [`docs/decisions/`](docs/decisions/)
· Agent/contributor rules: [`AGENTS.md`](AGENTS.md)
