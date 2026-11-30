# Plan: audio notes (record, and audio in Media)

- status: approved
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-29

## Goal

The user (2026-11-29, for 1.0): record audio notes, and add audio files through the
Media button. Both are stored in the note like videos (user's choice for media, plan
0016) and play on the canvas.

## Context and constraints

- Builds: **mara** and **mara-sync**. Rust: audio type sniffing; microphone permission
  plumbing on Linux and Android. Nothing in sync or the server.
- Videos already: `addMedia`, `video` items, blob URLs (WebKit bug 146351), Range,
  100 MB cap (plan 0016).
- wry 0.57 routes webview media permission requests: Linux via
  `connect_permission_request` (only if a handler is set), Android via
  `onPermissionRequest` + runtime permission. To check: whether Tauri 2.12 exposes the
  Linux handler, and adding `RECORD_AUDIO` to both Android projects
  (`scripts/android-variant.sh`). Windows (WebView2) shows its own permission prompt.
- The user prefers in-app popovers to new windows; the OS permission prompt is the one
  exception (it can't be avoided).

## Approach

- **Upload:** Media also takes MP3, M4A/AAC, Ogg/Opus, WAV, FLAC and WebM audio (Rust
  `media_mime`; Ogg/WebM decided by whether there's a video track: if unsure, `video`
  items still play audio-only files).
- **Record:** a **Record** button (ink-mode toolbar, next to Link) opens a popover above
  it: a red Record button, a timer and Stop (and Cancel). `MediaRecorder` with the
  format the platform supports (Opus in WebM/Ogg on Chromium-based and Android, AAC/MP4
  or Opus on WebKitGTK; checked at runtime). Stop → stored as a blob → an audio item at
  the view centre (or where you double-clicked last).
- **Audio item:** a compact card drawn by Mara: play/pause, progress bar (drag to seek),
  elapsed / total time, the file name or "Recording · 0:42". Played from a blob URL.
  Resizes in width only.
- Max recording length: up to the 100 MB cap (hours of Opus); a warning near it.

## Steps

- [ ] 1. Audio upload: Rust sniffing + tests; `audio` items with the in-app player; UI tests.
- [ ] 2. Recording: Record popover, `MediaRecorder`; Linux permission (Tauri hook or wry);
      Android `RECORD_AUDIO`; UI test with a fake microphone (Chromium flag).
- [ ] 3. Real checks: WebKitGTK record/playback, Android emulator (emulator mic), docs.

## Verification

`just check`; real WebKitGTK and Android emulator record → play → reopen note → play.

## Risks and open questions

1. If Tauri 2.12 doesn't expose the Linux permission handler, recording on Linux may need
   a small change in how the window is built (no new dependency expected).
2. Should a recording start immediately on pressing Record (recommended), or open the
   popover first and start on a second press?

## Log

- 2026-11-29: drafted from the user's request; waiting for approval.
- 2026-11-29: approved by the user; recording starts on a second press inside the popover ("press twice").
