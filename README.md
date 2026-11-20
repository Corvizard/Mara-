# Mara

A notes app that works like a blank sheet of paper. Place text anywhere, draw, and drop in
images, documents, calendars and video on a freeform canvas.

Mara keeps your notes on your own machine. If you want them on your other devices, point
it at a sync server you run yourself, with optional end-to-end encryption that stays out
of your way. A host with encryption turned on can't read your notes.

**Status:** early design, no usable build yet.

## Pick what you need

| Build | What it is |
|-------|------------|
| `mara` | The app: canvas, saving and loading. Fully local, no network code at all. |
| `mara-sync` | The app plus syncing between your devices, with optional encryption. |
| `mara-server` | A self-hostable sync server. |

All three use the same file format, so moving from `mara` to `mara-sync` keeps your notes as they are.

Platforms: Linux, Windows and Android first.

## Principles

Efficient, extensible, minimal, no over-engineering, and your data belongs to you.

## License

[AGPL-3.0-or-later](LICENSE).

## For contributors

Project brief: [`docs/PROJECT.md`](docs/PROJECT.md) · Architecture:
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) · Decisions: [`docs/decisions/`](docs/decisions/)
· Agent/contributor rules: [`AGENTS.md`](AGENTS.md)
