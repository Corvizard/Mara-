# Plan: Sync appearance across devices (optional, per device)

- status: draft (awaiting approval; after plan 0024)
- owner: claude-opus-5-5 · created: 2026-12-07

## Goal

A Mara Sync user can have the same look (theme, colours, backdrop pictures and their
placement) on all their devices, and can turn it off on any device.

## Context and constraints

- Today the look lives per device in `localStorage` (`app/src/theme.ts`, key
  `mara.theme`; pictures as data URLs). Nothing reaches Rust or the server.
- Mara Sync only (ADR 0007): the `mara` build has no sync. Shared code changes only where
  unavoidable, and must stay small.
- On an encrypted server the host must not see the pictures or settings (ADR 0003).
- Notes already sync as Yjs documents with blob records for pictures, encrypted or not,
  through the server and between nearby devices. Building a second channel would repeat
  all of that.

## Approach

- **One hidden settings note.** The look is stored in a reserved note (id `appearance`;
  real note ids are random, so it can't clash). It is a Yjs map with the theme fields,
  and each picture is a blob record. It syncs like any note, so it gets the same
  encryption, merging, nearby sync and storage accounting without new protocol or server
  code.
- **Hidden everywhere:** `list_notes` (`app/src-tauri/src/notes.rs`, shared by both
  builds, because they share the notes folder) skips the reserved id, so it never shows
  as a note, in search, or in folders. This is the only shared-code change: one line plus
  a test.
- **Toggle per device:** Appearance panel → "Same look on all my devices", shown only in
  Mara Sync. The row comes from `app/src/sync/` through a small hook, behind
  `VITE_MARA_SYNC`. Off by default.
  - Turning it on, when this device's look differs from the synced one, asks once: **Use
    this device's look everywhere** or **Use the synced look here**.
  - While on: changes here are written to the settings note, and changes arriving from
    other devices are applied live.
  - While off: the device ignores the note and never writes it. The note only exists
    once some device turns sync on.
- **Kept per device even when synced:** nothing at first. Window-relative placement
  (offset and zoom) is stored relative to the window, so it carries over between screen
  sizes. A per-device override could come later.
- Size: up to 4 pictures of a few hundred KB each count toward the account's server
  storage, like a note's pictures.

## Steps

- [ ] 1. Hidden settings note: reserved id, `list_notes` filter (+ Rust test), commands to
  read and write the look (`sync` feature only).
- [ ] 2. `theme.ts` load/save through a small store interface: `localStorage` by default;
  the sync module swaps in the settings note when the toggle is on. Live apply on remote
  change.
- [ ] 3. Toggle row + first-time choice in `app/src/sync/`; `just boundary`.
- [ ] 4. Tests: UI stand-in (toggle, choice, remote change applied); real run with two
  instances (`MARA_DATA_DIR`) on a local server, encrypted account: change the look on
  one, see it on the other; the server's files hold no readable picture or setting.
- [ ] 5. Docs: ADR (appearance as a hidden note), ARCHITECTURE, SELF_HOSTING (what syncs),
  STATUS.

## Risks and open questions

- **What should sync:** everything (theme, colours, pictures, placement) or colours only?
  Pictures are what costs upload and storage. The plan assumes everything.
- An older Mara Sync that doesn't know the reserved id shows it as an empty "Untitled"
  note until updated. Testers are on the newest builds, so this is acceptable now; say
  so in the release notes.
