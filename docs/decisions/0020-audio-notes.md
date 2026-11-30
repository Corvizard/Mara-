# 0020: Audio notes: stored in the note; recordings are 16 kHz mono WAV

- Date: 2026-11-29
- Status: accepted
- Decided by: user (storage, "press twice"), agent (format, from measurements; plan 0017)
- Affects: **mara** and **mara-sync**. `app/src/audio.ts`, `app/src/canvas.ts` (audio items),
  `app/src-tauri/src/lib.rs` (microphone permission), `app/src-tauri/src/notes.rs`
  (audio sniffing), `scripts/android-variant.sh` (RECORD_AUDIO).

## Context

The user wants to record audio notes and add audio files through Media, stored in the
note like videos (their choice, 2026-11-29).

## Decision

- **Audio items** (`kind: "audio"`, `blob`, `name`, optional `dur` in seconds) show
  Mara's own player: play/pause, seek bar, time. Played from a `blob:` copy, like videos
  (WebKit bug 146351).
- **Recording**: the Record button opens a popover; a second press starts (user). The
  microphone is captured with the Web Audio API and written as **16-bit mono WAV at
  16 kHz** (~1.9 MB a minute; the 100 MB media cap allows ~50 minutes).
- **Permission**: the app grants only the microphone (`on_permission_request`);
  WebKitGTK denies everything otherwise. Android declares `RECORD_AUDIO` and asks the user
  at the first recording; Windows shows WebView2's prompt.

## Alternatives considered

- `MediaRecorder` (Opus): ~20× smaller, but measured in WebKitGTK 2026-11-29: WebM
  recordings report a wrong duration (the first chunk's, e.g. 0.41 s of 2 s) and can't
  seek past it; Ogg is reported supported, then refuses to start. Chromium's WebM lacks a
  duration too. Revisit when platforms record a seekable compressed format.
- Encoding Opus ourselves (a WASM encoder): a sizeable dependency for size alone.

## Consequences

- Recordings are large compared with Opus; hosting limits are part of the later
  hosting-as-a-service topic (STATUS).
- Uploaded audio keeps its own format (MP3, M4A, FLAC, WAV, Ogg, WebM).
