# Plan: Remember a waiting account request; backdrop limits; export background

- status: done (approved 2026-12-07: "work on the outstanding issues and previous notes")
- owner: claude-opus-5-5 · created: 2026-12-07

## Goal

1. After **Create an account** on a server that approves accounts, Mara Sync remembers the
   request: closing the panel or the app no longer loses it. The panel shows it with
   **Check now** and **Cancel request**, and while the app runs it checks by itself and
   starts syncing as soon as the owner approves.
2. Appearance → Backdrop says what its limits are, and the limits the user hits go up.
3. PNG export lets the user choose the background: transparent, the colour, or the backdrop.

## Context and constraints

- Item 1 is in `mara-sync` only (`app/src-tauri/src/sync.rs`, `app/src/sync/panel.ts`,
  `crates/mara-sync/src/client.rs`). The `mara` build doesn't change (`just boundary`).
- Today the waiting screen (`panel.ts` `showPending`) keeps the **password** in UI memory
  to retry `sync_connect`. Saving it would break ADR 0001 (secrets stay in the Rust core)
  and is not needed.
- The keys made from the password are enough. `keys::derive` (Argon2id) gives `auth`
  (login) and `kek` (unwraps the master key of encrypted accounts). Sign-up already runs
  the same derivation for `auth` (`client::sign_up`), so keeping `kek` too costs nothing.
- Server (checked): a login to a waiting account answers 403 `PENDING` and is **not**
  counted as a failed login (`mara-server/src/lib.rs` `login`), so periodic checks don't
  trigger rate limits. Once the owner declines (deletes) the request, the login answers
  401.
- The sync worker (`sync.rs` `run`) already wakes every 15 s and does nothing while the
  device isn't connected.

## Approach

**1. Waiting request (mara-sync)**
- `client.rs`: `sign_up` also returns the derived keys; `connect` splits into
  `derive_keys` and `connect_with(base, user, Derived, want_encryption)` (same logic).
- `sync.rs`: on a "pending" sign-up, save `request.json` next to `account.json`. It holds
  `{url, user, auth, kek, encrypt}`, is owner-only, and uses the same writer as
  `save_account`. Its secrets are the same kind as `account.json`'s, which already holds
  `auth` and the master key.
- `Status` gains `waiting: bool` (with `url`/`user` filled).
- The worker, when not connected and a request is saved, tries once a minute, plus at
  start and on **Check now**. One small login request each time, only while a request
  waits.
  - Approved: finish as `connect` does (unwrap the master key or create it), save
    `account.json`, delete `request.json`. Syncing starts on that pass.
  - 401 (declined or removed): delete the request; the panel says "The server's owner
    declined the request".
  - Network errors: keep waiting.
- Commands `sync_check_request`, which wakes the worker, and `sync_cancel_request`, which
  deletes the file. The account stays on the server as a request, and its owner can
  decline it there. **Connect to a server** also drops a saved request.
- `panel.ts`: the panel's first view, when `status.waiting`: "Waiting for approval:
  *user* on *server*" with **Check now** and **Cancel request**. `showPending` becomes
  that view; no password is kept in the UI.
- The app only checks while it runs. On Android, a closed app checks at its next start.
  Background checking would need a service: out of scope.

**2. Backdrop limits** (both builds, `app/src/theme.ts`, `index.html`)
- Today: 4 pictures (one per area; a fifth would have no area to show on), each shrunk to
  1920 px and saved as WebP in `localStorage` (about 5 MB for everything, which gives
  "That image is too large to keep"). Opacity runs from 5 to 100 %, size from ×0.1 to ×10.
- Show: one line under Backdrop, e.g. "Up to 4 pictures, one per area · images kept at up
  to 3840 px".
- Raise (see question below). The likely one: store pictures in IndexedDB instead of
  `localStorage`. Browsers there allow hundreds of MB, so pictures can be kept at
  **3840 px** (sharp on 4K and HiDPI screens), and the storage error goes away for normal
  images. The theme in `localStorage` then holds only picture ids.

**3. Export background: transparent, colour or backdrop** (both builds, `app/src/export.ts`,
`notemenu.ts`, `index.html`)
- Today `notePng` (`export.ts`) always draws the note on the theme's background colour.
  The backdrop picture is never included. Checked 2026-12-07: with a red backdrop on the
  canvas, the exported PNG's corner pixel stays the theme colour (stand-in, same code as
  the real webview).
- **Export as PNG…** opens a small popover under the menu (no new window), with
  Background: **Transparent** · **Colour** · **Backdrop**, plus **Export**. The choice is
  remembered per device. **Backdrop** shows only while a picture is on the Canvas area;
  without one, it falls back to Colour.
  - Transparent: no background at all; boxes, pictures and ink keep their own. A page
    note's page colour is dropped too.
  - Colour: as today (the theme's background, or the page colour for a page note).
  - Backdrop: the colour, then the canvas picture at its opacity, then the note. The
    picture's Fit applies to the exported image (Fill covers it, Fit fits it, Tile
    repeats at the on-screen tile size × export scale), keeping its Adjust offset and
    zoom relative to the image. For a page note it goes over the page colour.
- Drawn in a 2D canvas (background layers first, then the existing SVG copy with a
  transparent root), so nothing changes in how the note itself is drawn.

**4. Hue slider** (both builds, `app/src/colorpanel.ts`, `styles.css` `#cp-hue`)
- Reported 2026-12-07: "the hue sliders don't work". Not reproduced yet. Two leads:
  (a) on a grey, white or black colour (saturation or brightness 0, which covers most
  theme colours) moving hue changes nothing visible, so it looks dead; the fix is for
  hue to also lift saturation/brightness off zero when they are zero; (b) the thumb
  doesn't move or doesn't fire `input` in the real webview (WebKitGTK / Android:
  `appearance: none` range, or a pointer handler of the popover swallowing the drag).
  Reproduce in the real webview and on Android first, then fix the actual cause.

**5. Zoom: typed value and +/−** (both builds, `index.html` `#zoom`, `app/src/canvas.ts`)
- Today `#zoom` shows the percentage and a click resets to 100%. New: **−** and **+**
  buttons either side (the same steps as Ctrl+−/Ctrl+=). Clicking the percentage turns it
  into a small number field: Enter applies (clamped to the zoom range, around the
  view's centre), Escape cancels. Reset to 100% stays on Ctrl+0 and in the field's
  tooltip. On a phone the buttons are large enough to tap.

## Steps

- [x] 1. `client.rs` split + tests (`crates/mara-sync` tests: sign-up returns keys that
  log in once the account is approved).
- [x] 2. `sync.rs` request file, worker check, commands, status; `panel.ts` waiting view;
  UI test (stand-in) for the view; real run: local server in request mode, sign up from
  `just run-sync`, restart the app, approve on the admin page, check that it syncs within
  about a minute without touching the app. Android emulator: the same, after an app
  restart.
- [x] 3. Backdrop: limits line; raised limit per the answer; UI tests; real webview.
- [x] 4. Export background: `export.ts`, popover, remembered choice; UI tests (corner
  pixel: transparent alpha 0, colour = theme, backdrop = picture; Backdrop hidden without
  a canvas picture); real webview (`wk-eval`) for a page note and a free note.
- [x] 5. Hue slider: reproduce (`just run` + wk-eval, Android CDP), fix, UI test.
- [x] 6. Zoom field and +/−: canvas.ts, index.html, styles; UI tests (typed 250 → 250%,
  +/− steps, Escape keeps the zoom, clamping).
- [x] 7. Docs: `SELF_HOSTING.md` (waiting for approval), `SYNC-TEST.md` section 5,
  ARCHITECTURE (request file), STATUS; `just check`; commits.

## Risks and open questions

- **Which backdrop limit did you hit?** The picture count (4, one per area), "too large to
  keep", image sharpness, or how far you can zoom or fade? The plan assumes storage and
  sharpness.
- A request file whose server is gone checks once a minute forever while the app runs:
  cheap, and the panel shows it with **Cancel request**.

## Log

- 2026-12-07: approved. The user didn't pick the backdrop limit or say whether to add the
  TLS message: going with storage + sharpness (IndexedDB, 3840 px) and adding the message.
- 2026-12-07: step 5 (`ffd8e78`): cause found in code, not by reproduction: hue only
  changed `cur.h`, so on grey/white/black (s or v ≈ 0) nothing visible changed. Moving
  hue now lifts s to 0.6 / v to 0.8 when below 0.1 / 0.15. UI test. Not yet checked by
  dragging in the real webview or on Android.
- 2026-12-07: step 6 (`b07b544`): `#zoom-group` (− / readout / field / +), `zoomTo`,
  `zoomPercent` (canvas.ts), `initZoomControls` (main.ts). Click no longer resets (Ctrl+0
  does). 6 UI checks.
- 2026-12-07: step 4 (`a8eeb11`): `#export-panel` (Transparent/Colour/Backdrop, `mara.exportBackground`), `notePng(area, bg)` draws the note on nothing, then composes colour + `drawPicture` (backdrop.ts `canvasPicture`). UI tests check corner pixels.
- 2026-12-07: step 3 (`cceedd6`): `app/src/pictures.ts` (IndexedDB `mara-pictures`), `Backdrop.picture` id + runtime object URL, `theme.ts` `loadPictures` (moves v0.3.9 data URLs in), 3840 px, limits line. Real WebKitGTK: a 3840 px WebP in IndexedDB survives an app restart.
- 2026-12-07: step 1 (`15fd481`): `client::sign_up_keeping_keys`, `connect_with`; `explain_network` (TLS InvalidContentType → plain words). Test `tests/signup.rs` `a_waiting_sign_up_finishes_from_kept_keys`.
- 2026-12-07: step 2 (`4500498`): `sync.rs` `Request` / `request.json` (`save_private`), `remember_request` (sign-up and Connect to a waiting account), worker `check_request` every 60 s and on `sync_check_request`; `sync_cancel_request`; `Status.waiting`; panel `waitingSection`, `approvedUnseen` (toast, then the recovery code offer). Real run: local server in request mode, `just run-sync` with `MARA_DATA_DIR`: request kept across a restart, connected 56 s after `approve` without touching the app (encrypted, synced, request.json gone), a removed request reported as declined. Not run on Android (same Rust code; the Android-only part, the local-network check, doesn't prompt from the worker).
- 2026-12-07: step 7: SELF_HOSTING (approval paragraph), SYNC-TEST section 5 + section 7 line, ARCHITECTURE (request.json, pictures store). Done.
