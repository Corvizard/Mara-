# Plan: URL attachments (web links and linked local files)

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-29

## Goal

The user (2026-11-29, for the first beta): attach URLs to a note, including local files. Online, a
URL shows its content (video, image, page); when it can't be reached, the URL itself shows.
Attachments are references the device resolves, so the sync server never carries videos.
Two devices must cope with a local file that lives in different places (or nowhere).

## Context and constraints

- Builds: **mara** and **mara-sync** (shared UI and app shell). Rust: a file-serving route
  in the app shell; nothing in `mara-sync`/`mara-server`.
- ADR 0007: `mara` has no network code. Here Rust still has none; the **webview** loads
  URLs the user put in their notes. That is a change of policy: new ADR 0018 amends 0007.
  The `mara` Android release has no INTERNET permission, so web URLs show as text there
  (the offline fallback), unchanged.
- CSP (`tauri.conf.json`) allows only app-local images now; it must allow `https:` media
  and the YouTube/Vimeo embed frames.
- Pasted/dropped images keep being copied into the note (blobs), as now.

## Approach

- **New item kind `link`**: `{ url }` plus, for local files, `{ rel, name, size }`.
- **Web URLs (`https:`/`http:`)**, shown by kind:
  - image (`.png .jpg .gif .webp .avif .svg`) → image;
  - video file (`.mp4 .webm .ogg .mov`) → `<video controls>`;
  - YouTube / Vimeo page → their embed player (`youtube-nocookie.com`);
  - anything else → a card with the URL (and favicon-free, no fetch); click opens the
    system browser.
  - Not loadable (offline, 404) → the card with the URL. Nothing loads until the note is
    open.
- **Local files**, desktop: each device has its own **media folder** (fixed default
  `~/Mara media`, created when needed, changeable in settings; user 2026-11-29). A file inside it is stored as its path *relative* to the
  folder, plus name and size; another device resolves it under its own media folder. A
  file outside the folder is stored by name and size and remembered per device (local,
  not synced). Missing → card with the name and **Locate…**; the located path is
  remembered on that device only. Absolute paths are never synced (meaningless elsewhere,
  and they reveal folder names).
- Local files are served by the app's `mara://` handler (with HTTP Range, so videos
  seek), only for paths an attachment in the open note resolves to.
- **Adding**: paste a URL (or drag a link) onto the canvas → a link item; a toolbar button
  "Link" asks for a URL or a file.
- **Android**: web URLs as above (mara-sync; `mara` shows text). Local files: not in the first beta
  (Android hands out content URIs, not paths); they show as cards with the name.

## Dependencies (need the user's OK)

- `tauri-plugin-opener` (open a URL in the system browser).
- `tauri-plugin-dialog` (pick a file or the media folder and get its *path*; a web file
  input only gives the bytes).

## Steps

- [x] 1. ADR 0018 (webview may load user-added URLs; media folder; no absolute paths
      synced); CSP; dependencies.
- [x] 2. `link` item for web URLs: rendering by kind, card fallback, open in browser,
      paste/drag a URL, toolbar button. UI tests.
- [x] 3. Local files: media-folder setting, relative paths, per-device locate, `mara://`
      route with Range; Rust tests for the route and path checks.
- [ ] 4. Checks: real WebKitGTK (YouTube, mp4, local video seek, offline fallback),
      Windows via the release build, Android emulator; docs.

## Verification

`just check` (new UI + Rust tests); real-webview checks listed in step 4; two-instance
sync check that a relative media file resolves on both and a missing one shows Locate….

## Risks and open questions

1. **Web content in plain Mara**: OK that `mara` (the local build) loads the URLs you add?
   (Recommended: yes; only your own links, and Rust stays network-free.)
2. The two dependencies above.
3. Media folder default: `~/Mara media` (created on first use)? Or ask on first link?
   (Recommended: ask on first local link, with that default filled in.)

## Log

- 2026-11-29: drafted from the user's answer. User answers: web URLs load in plain Mara
  too (yes); media folder: fixed default. Dependencies: the user asked about licensing
  first. Survey: Tauri and both plugins are MIT OR Apache-2.0; all ~480 crates are
  permissive or MPL-2.0 (file-level); npm deps MIT; fonts OFL. The AppImage bundles LGPL
  WebKitGTK/GStreamer (notice + source-offer duty when distributing). Mara itself is
  AGPL-3.0 (ADR 0002): sellable; the user, as sole copyright holder, can dual-license.
  Waiting for the dependency OK.
- 2026-11-29: while the dependency OK is pending, did the parts that don't need it. Step 1:
  ADR 0018, CSP (`https:`/`http:` images and media; frames only youtube-nocookie and
  Vimeo). Step 2 except "open in the browser": `app/src/links.ts` (kind by URL, card
  fallback, retry on `online`), `link` items in `canvas.ts` (resize like images, copy and
  duplicate, drop a `text/uri-list`), paste of a lone URL (`clipboard.ts`), toolbar Link
  popover (`images.ts`). A selected link's own controls (play, video controls, URL text)
  bypass the canvas's pointer capture. Verified: 14 new UI checks with routed requests
  (image, failing video → card, YouTube thumbnail → player, page card, popover, offline →
  card → online → image, duplicate). Left: open in browser (opener), step 3 (dialog).
- 2026-11-29: CSP checked in a **release** build (dev builds don't enforce it: an
  `example.com` frame loaded there without a violation). Release (`tauri build
  --no-bundle`, isolated `XDG_DATA_HOME`, inspector on): a Wikimedia PNG and a YouTube
  thumbnail load, the youtube-nocookie player isn't blocked, and an `example.com` frame is
  refused (`frame-src`).
- 2026-11-29: the user asked for the Image button to become **Media** and take videos
  that behave like YouTube links. User decision: **uploaded videos are copied into the
  note** (blobs, like images) for now; the long-term strategy for hosting as a service
  (size limits against abuse) is a separate topic. Playback: still + ▶ like YouTube.
  Done: Rust `media_mime` (MP4/MOV/WebM/Ogg by content; HEIF excluded), `Range` (206/416)
  in `serve_blob`, CORS for the app's own origins only; UI `addMedia` (100 MB cap per
  video, size from metadata), `video` items (share link styles), copy/paste across notes.
  Gotcha (KB `tauri-2-apps.md`): WebKitGTK can't play media from a custom scheme (WebKit
  bug 146351: error 4 even with a plain 200) and `fetch` of it failed on CORS; videos now
  play from a `blob:` URL fetched from `mara://`. Verified: Rust tests (sniffing, ranges,
  origins); UI test with a MediaRecorder WebM; real WebKitGTK: MP4 and WebM play and seek.
- 2026-11-29: the user approved both dependencies (`tauri-plugin-opener`, `tauri-plugin-dialog`).
- 2026-11-29: plugins added (exact versions; `just boundary` still ok: the dialog plugin
  brings D-Bus crates for the desktop file portal, no network). Opener capability scoped to
  `https://*` and `http://*` only (the plugin default also allows mailto/tel and
  reveal-in-folder). Selected link items show "Open ↗". Verified: UI test (stand-in
  records the URL); real app refuses `file:///etc/passwd`. Not opened a real page here
  (it would pop a browser on the user's desktop). Left: step 3 (local files).
- 2026-11-29: step 3 done (and step 4's checks as far as possible). `files.rs`: Rust opens
  the dialogs itself (the page never passes a path); per-device `local-files.tsv` (media
  folder + fid → path; never synced); a note stores `fid`, `rel` (inside the media folder),
  `name`, `size`, `fkind`; resolve by the list, else by media folder + `rel`, size must
  match; `rel` can't step outside the folder; inline up to 200 MB (the page must hold it:
  WebKit bug 146351), else a card with Open. UI: "Link a file on this device…" and the
  media folder in the Link popover (hidden on Android); `file` items; Locate… on a missing
  file. Verified: Rust tests (relative paths, escapes, reopen, resolve by size); UI tests
  with a stand-in device; real app: the commands resolve, refuse a wrong size, refuse
  `../`, read only known files. Not verified: the native dialogs themselves (can't click
  them here; the user can), Windows.
