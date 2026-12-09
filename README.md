
<p align="center">
  MY LOGO WILL GO HERE ONCE I HAVE ONE!
  <br>
  <img src="docs/brand/logo.png" alt="Mara logo" width="128">
</p>

<h1 align="center">Mara-</h1>

<p align="center">
  <!-- YOU: one line, in your words. Current wording: -->
  A notes app that works like a blank sheet of paper.
</p>

<p align="center">
  <a href="https://github.com/Corvizard/Mara-/releases">Download</a> ·
  <a href="docs/SELF_HOSTING.md">Self-hosting guide</a> ·
  <a href="#sync-between-your-devices">Sync</a> ·
  <a href="LICENSE">AGPL-3.0</a>
</p>

![A note in Mara: headings, a checklist, a picture and pen marks on one canvas](docs/screenshots/canvas-dark.png)

## Why Mara-

Mara- is a project born from my own personal need for a note-taking app that suits the way I think and work. I find most other tools are either lacking or overwhelming in their feature-suites, not giving me enough ways to express myself, or distracting from the simple desire to write down a thought or idea as it comes to me. Mara-, I believe, is the ultimate note-taking app for the individual whose organizational style LOOKS disorganized to others.

Oh, and syncing is built into the app with simple pairing between devices, and/or connecting to a server you've been granted access to. Keeping that paywalled is kind of crazy, isn't it??

Mara- ships as either the standalone, lightweight client with no syncing built in, and the default app with syncing functionality. The server tool is also available for those willing to self-host.

The name Mara- is short for Marathon. I like the imagery of your different clients passing notes to each other like a relay marathon.

## AI DISCLAIMER

Mara- was created using Claude Code, lots of thinking, and even more testing. I am no programmer and never will claim to be! The current app icon was automatically generated as a placeholder and I will be creating my own art assets in time.

## What it does

<!-- Keep this list short; one screenshot says more than three bullets. -->

- **A freeform canvas.** Put text anywhere, draw with the pen, drop in pictures, video,
  audio recordings and links. Text supports Markdown: headings, checklists, bold, lists.
- **Folders and search** in the sidebar.
- **Your look.** Light, dark and colour themes, your own colours, and backdrop pictures
  behind the sidebar, toolbar or canvas.
- **Export** a note as a PNG (transparent, on its colour, or on its backdrop) or as
  Markdown.
- **Optional sync** between your devices: directly on the same network, or through a
  server with end-to-end encryption.

<p>
  <img src="docs/screenshots/canvas-light.png" alt="The same note in the Light theme" width="49%">
  <img src="docs/screenshots/appearance.png" alt="The Appearance panel: themes, colours and backdrop" width="49%">
</p>


## Pick what you need

| Build | What it is |
|-------|------------|
| **Mara-** | The app: canvas, saving and loading. Fully local, no network code at all. |
| **Mara- Sync** | The app plus syncing between your devices, with optional encryption. |
| **Mara- server** | A self-hostable sync server. |

All three use the same file format: moving from Mara- to Mara- Sync keeps your notes as
they are, and both can be installed side by side.

## Install

Downloads are on the [releases page](https://github.com/Corvizard/Mara-/releases), with
SHA-256 sums in `SHA256SUMS.txt`.

- **Linux:** `.deb` (Debian, Ubuntu) or `.rpm` (Fedora, openSUSE). The AppImage runs on
  most distros without installing: make it executable and run it.
- **Windows:** the `-setup.exe` installer installs for your user only. It isn't signed
  yet, so SmartScreen may warn about an unknown publisher.
- **Android:** the `.apk` files. Open one on the phone and allow "install unknown apps".
  If Android says "There was a problem parsing the package", download it again: the file
  is incomplete.
- **Server:** see the [self-hosting guide](docs/SELF_HOSTING.md).

<!-- YOU: if you publish to Flathub, F-Droid, winget etc. later, list them here first. -->

## Getting started

<!-- A three-step tour. Keep each step one sentence; the canvas teaches the rest. -->

1. **Double-click** anywhere on the canvas to write, or pick **Text** and click (or drag out
   a width for the text to wrap in). Type `# ` for a heading or `- [ ] ` for a checklist.
   Text follows markdown formatting.
2. Pick **Draw** in the toolbar to write or sketch with the pen; **Media** adds pictures,
   video and audio.
3. Notes save themselves. Use **+ Folder** in the sidebar to sort them.

<details>
<summary>More: colours, zoom and export</summary>

![The colour picker over the toolbar](docs/screenshots/colour-picker.png)

- The last swatch in the toolbar opens a colour picker for the pen and for text.
- Keys for the tools: **S** (or V) select, **D** draw, **E** erase, **T** text. **Esc** stops
  typing, clears the selection and goes back to Select.
- Click the zoom percentage to type a value, or use − and +. Ctrl+0 goes back to 100 %.
- **⋯ → Export as PNG** asks for the background first:

![Export as PNG with background choices](docs/screenshots/export.png)

</details>


## Sync between your devices

Sync is in **Mara- Sync** only. Open **Sync** in the top bar.

![The Sync panel: nearby devices and a server](docs/screenshots/sync-start.png)

**Same network, no server:** choose **Pair a device** on one device and **Enter a code**
on the other.

![Pairing: a four-letter code to type on the other device](docs/screenshots/nearby-pair.png)

**From anywhere:** connect to a Mara- server, yours or a friend's. Keep **Encrypt my
notes** on and the server holds only data it can't read.

<p>
  <img src="docs/screenshots/sync-connect.png" alt="Connect to a server" width="49%">
  <img src="docs/screenshots/sync-connected.png" alt="Connected, encrypted and synced" width="49%">
</p>

On an encrypted account, make a **Recovery code** right away and keep it safe: without it
and your password, nobody can get the notes back, including you.

Your customization also syncs across devices (optionally) so you can keep your vibe consistent!

## Run your own server


One small program with an admin page: accounts, sign-up rules, storage limits and
internet access (HTTPS with a free certificate).

![The server's admin page](docs/screenshots/server-admin-top.png)

Step by step: [docs/SELF_HOSTING.md](docs/SELF_HOSTING.md).

## Privacy


- Your notes are files on your own device.
- **Mara-** has no network code at all.
- With encryption on, a sync server sees neither the contents nor the names or structure
  of your notes. Keys never leave the app's core.

## Status

Early early early early early... early build. If you are seeing this page, you were likely linked to it. In that case, thank you for testing! Otherwise, please enjoy anyways?!

Before 1.0. Linux, Windows and Android.

## Roadmap

Get hands-on long-term experience with the app and develop based on my own observations and user feedback. Ultimate goal will be to have Mara- be the go-to notetaking app for people like me.

## Contributing

I'm not exactly a Github veteran so apologies if I fumble repository ettiquete. In that regard, please feel free to mention suggestions or bugs and I will work to resolve or implement as I see fit. No plans to integrate direct code submissions.

Project brief: [docs/PROJECT.md](docs/PROJECT.md) · Architecture:
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · Decisions:
[docs/decisions/](docs/decisions/) · Contributor and agent rules: [AGENTS.md](AGENTS.md)

## License

[AGPL-3.0-or-later](LICENSE).

The placeholder Popuko image at the top (`docs/brand/logo.png`) is not mine and is not
covered by the license; see [NOTICE](NOTICE).

<!-- YOU (optional): credits, thanks to testers, the logo artist. -->
