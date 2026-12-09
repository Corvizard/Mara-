# Status

_Last updated: 2026-12-07 by Claude Code / claude-opus-5-5_

## Current state

- Works (mara): canvas (text, ink, images, pan/zoom, **rotation** (handle; two-finger twist on touch; snaps to 90°), two-finger pan/pinch, undo/redo/delete buttons for touch, autosave); Linux and Android. Phone note list closes on outside tap. **Optional page size per note** (Page panel: presets or W × H; ADR 0012) and **fit to screen** (Fit button, `F`, automatic on open on phones). Test APK v2 (`just apk-test`) sent to the user 2026-11-21. Release 5.97 MB.
- Works (mara-sync + mara-server): sync with **optional end-to-end encryption** (plans 0005, 0006; ADR 0010, 0011). Verified by automated two-device tests (plain and encrypted, plaintext scan) and real-app checks. **Phase 3** (plan 0008, ADR 0013): password change, recovery code (encrypted accounts), client-side snapshot compaction of server logs; two-device tests cover all three. Checked in the real app too: two instances driven via `scripts/dev/wk-eval.mjs` (plan 0008 Log).
- Works (canvas editing, plan 0011): box select (mouse drag on empty canvas; pan with wheel, Space or middle drag), Shift+click, Ctrl+A, drawings selectable; group move, nudge and delete as one undo step; Ctrl+C/X/V/D within and between notes (system clipboard gets plain text; other apps' text pastes as a box); Ctrl+=/-/0 and zoom readout; Ctrl+N, Ctrl+\ (note list), Ctrl+F; empty-note hint.
- Works (Markdown text boxes, plan 0018; ADR 0019): each box is Markdown, shown as a **live preview** (markup hidden except on the caret's line; user, 2026-11-30) (headings, inline styles, lists with Enter/Tab, click-to-tick checklists, quotes, code, tables, `<u>`); one CodeMirror editor at a time, other boxes static; B/I/U on highlighted words inline, otherwise whole box.
- Works (audio, plan 0017; ADR 0020): Record popover (press twice) → 16 kHz WAV audio note; Media takes audio files; Mara's own player. Microphone permission on Linux (Tauri hook) and Android (`RECORD_AUDIO`).
- Works (text styling, plan 0012; ADR 0015): font (four bundled, Inter default; plus installed fonts via "More fonts…"), size presets and custom 8–200, colour (swatches), alignment, B/I/U and Ctrl+B/I/U, on every selected text box; the toolbar swaps to text controls while only text is selected.
- Works (local files, plan 0016; ADR 0018): "Link a file on this device…" stores a reference (fid, path inside the media folder, name, size); each device resolves it or shows Locate…; Open in its app. Desktop only.
- Works (media handling, 2026-11-30): a click on a video only selects/moves it; ▶ button on the selected video, double-click/tap, or K plays. Text boxes always above media; drawings above all. Text button in the toolbar.
- Works (web links, plan 0016; ADR 0018): paste/drop a URL or use the Link popover; images, videos, YouTube (player on play), Vimeo shown live, a URL card when offline or unloadable; "Open ↗" in the browser (opener, http/https only).
- Works (Media button, plan 0016): images and videos (MP4/MOV/WebM/Ogg, ≤ 100 MB) copied into the note; videos show a still + ▶ like YouTube links.
- Works (canvas polish, plan 0015): custom colours from an in-app popover on the colour-wheel swatch (last 4 kept per device); one cycling alignment button; rotate a selection (handle on the dashed box, two-finger twist), drawings and boxes together; drawings always above images (tested).
- Works (text on an arc, plan 0014; ADR 0017): a bend handle (diamond on a selected text box's top edge) arcs the text up to a full circle either way; straight while typing.
- Works (note list, plan 0010; ADR 0014): folders (one level; stored in each note's `meta.folder`, so they sync encrypted with no index note), search by title/folder, last-edited order, window title. List served from the `index.tsv` cache (0.36 ms vs 44 ms for 200 notes).
- Works (Android, plan 0009): two packages side by side, `org.mara.app` (`just apk-test`; release has **no INTERNET permission**) and `org.mara.sync` (`just apk-sync`; release allows `http://` for home servers). Emulator: encrypted sync with a desktop instance both ways. Test APKs `target/mara-test-arm64.apk` and `target/mara-sync-test-arm64.apk` (2026-11-28; include the phone header fix).
- Works (Appearance, plan 0022; both builds; branch `feat/nearby-sync`): ⋯ → Appearance…: theme presets (System, Light, Dark, Sepia, Midnight, Forest), each of the six interface colours changeable through the colour popover (collapsed section), and up to four **backdrop** pictures, each seen through the parts ticked for it (sidebar, top bar, canvas, toolbar; one picture per part), with fit, opacity and drag/pinch placement (collapsed section); per device.
- Works (plan 0019, ADR 0021; in `main`): **pinch** scales and turns an item or a selected group at once (text: size + width; media keep proportions; drawings scale points and width); **Snap to grid** (per device, 20 units, guide lines while dragging, no dots; Alt places freely, `G`); **export as PNG** (webview draws an SVG `foreignObject` copy; verified on WebKitGTK) **or Markdown** (rows by vertical overlap, left to right; media as placeholders); saved through the system dialog + `tauri-plugin-fs`. The header's "⋯" menu holds Page size, Snap to grid, both exports (replaces the Page button). All popovers share `.panel` + `dom.dismissable`.
- Works (mara-sync, plan 0020, ADR 0022; branch `feat/nearby-sync`, not merged): **nearby sync**: devices pair with a 4-character code and sync directly on the same network, no server, next to server sync (Sync panel: "Nearby devices" + "Server"). mDNS discovery, TLS with device keys, one group spread by every meeting. **Keep syncing** in the tray (desktop) or in the background (Android foreground service), both off by default. Verified: 11 Rust tests, two desktop instances, Android 17 emulator ↔ desktop (background sync works; without it the app freezes). Android 17 local-network permission asked on first LAN use (server sync too). Not yet tried by the user.
- Release (plan 0013, ADR 0016 *proposed*): `v*` tag → CI draft release (Linux deb/rpm/AppImage, Windows NSIS unsigned, server tarball, Android APKs once the release-key secrets exist). Draft releases `v0.2.0`, `v0.3.0`, `v0.3.1`, `v0.3.2` (release candidates; APKs for `v0.3.2` built locally with the debug key and attached by hand). CI also type-checks Android on every push (job `android`).
- In progress (mara-server, plan 0021, branch `feat/nearby-sync`): built-in HTTPS with Let's Encrypt (domain or IP) and UPnP; hardening for an open internet server (throttling, sessions, body/connection/memory limits, quotas, image collection); sign-up modes (open / request / invite) with optional email verification; **admin page** at 127.0.0.1:8788 (accounts, invites, mail, limits, internet access on/off). Mara Sync sign-up without a code built (step 6: Create an account → request/open/invite, email code, waiting for approval, recovery code); checked on desktop and the Android emulator; emailed-code screen unchecked. Not yet tried on the internet.
- Broken / known issues: notes don't move between mara and mara-sync on a phone except through sync (separate sandboxes; no export/import). Windows: user-tested 2026-11-29 (v0.2.0 installer).
- Next up (priority order):
  Desktop roadmap (user, 2026-11-28; finish desktop before the phone test). Each item gets a plan:
  1. ~~Note list + folders~~ done 2026-11-28 (plan 0010).
  2. ~~Canvas editing + shortcuts~~ done 2026-11-28 (plan 0011): copy/paste/duplicate, multi-select, arrow-key nudge, empty-canvas hint, zoom keys + indicator, Ctrl+N, Ctrl+\ (note list).
  3. ~~Text styling, whole box~~ done 2026-11-29 (plan 0012). Next in this line: **inline rich text** as its own plan (dependency + ADR).
  4. Release packaging (`docs/plans/0013-release-packaging.md`): CI release works (`v0.2.0` draft, 2026-11-29). Left: Android release key + secrets (user).
  5. ~~Windows check~~ done 2026-11-29: the user installed the `v0.2.0` NSIS build on Windows: "works beautifully".
  6. ~~Text on a path~~ done 2026-11-29 (plan 0014, bend to an arc); drawing a free path for text is a later idea.
  7. ~~User requests 2026-11-29~~ done: 0015 canvas polish, 0016 links + media + local files, 0017 audio, 0018 Markdown (100 boxes render in ~32 ms). User testing release candidate v0.3.2.
  Then: user's phone test of both APKs (built 2026-11-28).

## Start here

- **The user is testing `v0.3.9`** (draft release, all platforms + APKs, tagged from `feat/nearby-sync` 2026-12-07): Mara Sync **Create an account** (request/open modes; `app/src/sync/panel.ts` `showCreate`), **Appearance** (themes + backdrops; `app/src/theme.ts`, `backdrop.ts`, plan 0022), server **storage per account** and **move the data folder** (admin page; plan 0023, `crates/mara-server/src/datadir.rs`), open sign-up needs a total limit, email section hidden. Fix what they report first.
- **v0.3.10 released as a draft** (2026-12-08; all desktop builds, server, and both APKs built here from the tag). Fixed after the tag, on the branch: toolbar width (`17dae5e`) and the hue slider's mouse drag (`8820010`, not pushed yet). They ship in the next release.
- **Plan 0021** steps 1–8 done; invitation links dropped by the user.
- Older pointers (pinch, Markdown, audio, folders, recovery …): `docs/status-archive.md` and the ADR index in `docs/decisions/`.

## Blocked / waiting on the user

- Answers for plans 0024/0025 (end of each plan): which backdrop limit the user hit; whether appearance sync carries pictures or colours only; approval to build 0024 then 0025; whether to add a plain-words message for the TLS "InvalidContentType" error (plan 0024).
- APK "There was a problem parsing the package" on a tester's phone (downloaded via Discord): the release APK is valid and installs on the emulator over v0.3.8 and fresh; likely an incomplete download. Asked the user whether to publish v0.3.9 as a public pre-release so testers download from GitHub.
- A tester can't reach `mara.summontome.xyz` from their home Wi-Fi (works on their cellular data): their network filters that name. Options given to the user, cheapest first: `nslookup` check → Private DNS on their devices; a second tunnel hostname; Cloudflare WARP; Tailscale share (`http://<tailscale ip>:8787`). No Mara change needed. KB `home-server-reachability.md` (last entry).
- Older, possibly stale: the combined sync test (`docs/SYNC-TEST.md`), the Android release key and CI secrets, ADRs 0016/0017 confirmation.

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

### 2026-12-08 (new README pushed): Claude Code / claude-opus-5-5

- Done: README rebuilt from the user's `README.draft.md` ("Mara-" naming is intentional, AI disclaimer, Popuko placeholder logo `docs/brand/logo.png`, `docs/screenshots/`); `NOTICE` says the logo is not covered by the license (LICENSE stays verbatim AGPL). Pushed to `feat/nearby-sync`.
- Unfinished: README reaches GitHub's front page only when `feat/nearby-sync` merges into `main`.
- Next: user may delete `README.draft.md`; `docs/brand/mockups/` is untracked on purpose. Replace the placeholder logo before going public (it stays in git history).
- Pointers: `README.md` top and "License"; `NOTICE`.
- KB: nothing transferable.

### 2026-12-08 (v0.3.10 released; hue slider fixed): Claude Code / claude-opus-5-5

- Done: v0.3.10 tagged and built (draft, 13 files; APKs built locally from the tag and uploaded with checksums). CI caught the toolbar 5 px too wide after the zoom −/+ buttons; fixed `17dae5e`. Hue slider couldn't be dragged with a mouse on desktop (the colour panel cancels presses to keep text focus, which cancels a range input's drag; touch was unaffected); it now follows the pointer itself (`8820010`), with a real-drag UI test that fails without the fix, checked in the WebKitGTK webview.
- Unfinished: `8820010` not pushed (push needs the user's OK); no Android check of the slider change (touch worked before).
- Next: push; next release (v0.3.11) carries both fixes.
- Pointers: `app/src/colorpanel.ts` (hue drag); `app/tests/ui.test.mjs` "the hue slider follows a drag".
- KB: added `web-ui-gotchas.md` "A range slider won't drag with a mouse" (AI_BASE); `tauri-2-apps.md` is past 200 lines and should be split.
- Gotchas: test UI controls with real pointer input, not `value` + `input` events.

### 2026-12-08 (plans 0024 and 0025 built): Claude Code / claude-opus-5-5

- Done: plan 0024 (hue on grey colours `ffd8e78`, zoom field and −/+ `b07b544`, export background `a8eeb11`, backdrop pictures in IndexedDB at 3840 px `cceedd6`, waiting sign-up remembered and auto-connected `15fd481` `4500498`, plain words for filtered-network TLS errors) and plan 0025 (same look on all devices, hidden note `appearance`, ADR 0025; `b1aa3b8` `ab17a26`). APK "problem parsing the package": the release file is valid (installs on the emulator over v0.3.8 and fresh); likely a damaged download via Discord.
- Unfinished: no Android run of the new features; not released (v0.3.10 needs `just version 0.3.10`, tag and push, which require asking).
- Next: ask the user about releasing v0.3.10; then an Android check (emulator: waiting request after an app restart, appearance sync with the desktop).
- Pointers: `docs/plans/0024-waiting-request-and-backdrop-limits.md` and `docs/plans/0025-sync-appearance.md` (Log); `app/src-tauri/src/appearance.rs`; `app/src/sync/appearance.ts`; `app/src-tauri/src/sync.rs` `check_request`.
- KB: added `tauri-2-apps.md` "Two instances of one Tauri app share webview storage" (AI_BASE 6604dc8); used none.
- Gotchas: `pkill -f` with a pattern that's also in the shell's own command line kills that shell (exit 144): run it as its own command. Stand-in UI tests don't cover the sync UI.

### 2026-12-07 (data folder move, review follow-ups, v0.3.9, next plans): Claude Code / claude-opus-5-5

- Done: plan 0023 (move the data folder from the admin page, `crates/mara-server/src/datadir.rs`); open sign-up needs a total storage limit; email section hidden; `v0.3.9` tagged and pushed, draft release with 11 CI files + 2 local APKs; Android version fix `ad0d19b` (APKs said 0.1.0: `tauri.conf.json` now reads `package.json`).
- Unfinished: plans 0024 and 0025 drafted, awaiting the user's approval and answers.
- Next: on approval, plan 0024 step 1 (`crates/mara-sync/src/client.rs` `connect` split).
- Pointers: plans 0024/0025 "Approach"; `app/src/export.ts` `notePng`; `app/src-tauri/src/sync.rs` `run` (worker loop, 15 s).
- Also: diagnosed a tester's `io: received corrupt message of type InvalidContentType` / `ERR_SSL_PROTOCOL_ERROR`: their home network filters `mara.summontome.xyz` (server fine; DNS is Cloudflare-proxied, all names → 172.64.80.1; cellular works). Workarounds listed under "Blocked / waiting".
- KB: added `~/AI_BASE/knowledge/tauri-2-apps.md` "Android APK stuck at version 0.1.0" (AI_BASE cf40aea) and `home-server-reachability.md` "One user gets ERR_SSL_PROTOCOL_ERROR…" (AI_BASE 107af77); used `tauri-2-apps.md:93-113` (two Android packages).
- Gotchas: export never draws the backdrop picture (checked by pixel 2026-12-07), only the theme colour. The v0.3.9 APKs still report 0.1.0 (built before the fix).

### 2026-12-07 (review fix, Appearance; plan 0022): Claude Code / claude-opus-5-5

- Done: user dropped invitation links and the Manage server link, paused email work, confirmed the internet test (plan 0021 complete). Review fix: a full server no longer spends an account code (test). Appearance (plan 0022): `app/src/theme.ts`, ⋯ → Appearance…, colour popover usable from any anchor (`colorpanel.ts` `openColorPanel`).
- Verified: `just check` (14 new UI tests); real WebKitGTK webview (preset, emblem, popover placement). Not checked: Android.
- Review findings left for the user: open sign-up with default limits allows ~200 GB (100 accounts × 2 GB; total limit off); email verification is built but untried (lettre + SMTP code).
- Then: the sidebar image became a shared backdrop, then up to four pictures, one per area (`app/src/backdrop.ts`, `theme.ts`; desktop webview checked, Android checked for the single-picture version).
- Then: storage per account on the admin page (Storage…; `config.json` `account_storage`).
- Then: plan 0023, move the data folder from the admin page (at the next start; `src/datadir.rs`, pointer `moved-to.txt`).
- Next: user's call on those two; v0.3.9 when they want testers to get the new sign-up and Appearance.
- KB: nothing transferable.

### 2026-12-07 (Mara Sync sign-up without a code; plan 0021 step 6): Claude Code / claude-opus-5-5

- Done: "Create an account" in the Sync panel (asks the server's mode; request → waiting screen with Check again; open → connected; invite/old server → code form). Email-code screen, Connect routes waiting/unverified accounts to their screen, recovery code offered after any sign-up. Commands `sync_signup_mode`, `sync_verify_email`, `sync_new_email_code`; `sync_sign_up` code optional.
- Verified: `just check`; real Mara Sync webview (wk-eval) against a scratch server in request, open and invite modes. Android emulator: request flow end to end. Not checked: emailed-code screen (no mail account here).
- Also: emulator check; user paused email work and dropped the Manage server link; step 7 docs (SYNC-TEST rewrite, ADR 0024, ARCHITECTURE).
- Next: plan 0021 step 8 with the user (`docs/SYNC-TEST.md` section 7).
- KB: nothing transferable.

### 2026-12-07 (release fixes, account codes, ports; plan 0021): Claude Code / claude-opus-5-5

- Done: v0.3.7 (CI-built Mara Sync had no sync UI: flag in git-ignored `.env.sync`, now in `app/vite.config.ts` + positive boundary check; AppImage GStreamer plugins). Account codes per ADR 0023 (admin page / `invite NAME` → Mara Sync "I have an account code"; page password form removed). Console prints device addresses; `config.json` `ports` with a first-start prompt and admin "Ports". v0.3.8 tagged, pushed, APKs attached (user asked).
- Verified: `just check`; codes in the real Mara Sync webview (wk-eval) against a scratch server; admin page in headless Chromium; port prompt in a pty. Not run: downloaded AppImage on Arch.
- Unfinished: plan 0021 step 6 remainder (code-less sign-up UI), steps 7–8.
- Next: user's v0.3.8 report; then `app/src/sync/panel.ts` sign-up for open/request modes (client already has `client::sign_up`, `verify_email`).
- Pointers: `docs/decisions/0023-account-codes.md`; `crates/mara-server/src/lib.rs` signup handler (`coded`); `crates/mara-server/src/main.rs` `ask_ports`; `scripts/check-boundary.sh` end.
- KB: added `~/AI_BASE/knowledge/tauri-2-release-builds.md` (AI_BASE 0ba6aa7: .env mode flag, AppImage GStreamer, appindicator); used none.
- Gotchas: in wk-eval, scope `form` queries to the sync panel (other forms exist); `cargo clippy` doesn't rebuild `target/debug/mara-server`; don't read `app/.env.sync` (permission denied; now unused).

### 2026-12-06 (server hardening, security review, sign-up, admin page; plan 0021 steps 1–5): Claude Code / claude-opus-5-5

- Did: HTTPS + Let's Encrypt + UPnP (f96cf9d); plan 0021 rewritten (sign-up modes, email verification with `lettre`, admin page; approved); abuse limits (4959d8a); storage quotas, bounded cache, unknown-note delete (ebf11e4). `just check` passes.
- Also: step 3c (82140dd: deleted notes freed, image collection, engine re-sends a note the server lost); full security review (findings R1–R9 in plan 0021 Log); R2+R6 fixed (03938c3). User accepted R1 (pairing, LAN-only) as is: document "pair on a trusted network".
- Also: review fixes R3–R5, R7, R8 (08f77db); step 3 sign-up modes + approvals + invites + CLI (35fb2bc); step 3b email verification with `lettre` (9058c15). Nearby fixes (R2, R6) not yet tried in the real app (two instances / emulator).
- Also: step 4 admin page on 127.0.0.1:8788 (bd6d5d1, proxy-header refusal 1e03cd7); step 5 internet access from the page (6f38f06; SELF_HOSTING section 4 written). Page checked in headless Chromium; the real UPnP + Let's Encrypt path from the page is untested (needs the user's router, step 8).
- Release: branch pushed (user asked); `v0.3.3` tag's Linux mara-sync bundle failed (CI lacked `libayatana-appindicator3-dev` for the tray; fixed in 4850f80, both workflows); released as `v0.3.4` instead (no tag force-push). APKs built locally (debug-key signed) and attached to the v0.3.4 draft by hand. User is testing v0.3.4 on all platforms. 2026-12-07: SELF_HOSTING.md rewritten in setup order (user: "confused and ordered poorly"); admin page + guide for an existing Cloudflare Tunnel / web server on 443 (own subdomain, nothing entered on the page); Windows server build added to the release (`server-windows`); `v0.3.5` tagged for the user's Windows server test. Then: double-click start (`Start Mara server.cmd`, `--open`), account form + home address on the admin page (v0.3.6). User tested the Windows server through their Cloudflare Tunnel (mara.summontome.xyz, works). 2026-12-07 fixes in v0.3.7: CI-built Mara Sync desktop had **no sync UI** (flag in git-ignored `app/.env.sync`; now in `vite.config.ts`, boundary check requires it) and the AppImage crashed on audio/video (no GStreamer plugins; `bundleMediaFramework`). KB `tauri-2-release-builds.md` (AI_BASE 0ba6aa7). v0.3.7 published as a draft with APKs. Then (committed, after v0.3.7, unreleased): account codes per ADR 0023 (f1c9f64: admin page/`invite NAME` → Mara Sync "I have an account code" → owner sets the password), console device addresses + saved ports with a first-start prompt and a Ports section (70b4786). Released as `v0.3.8` (user asked; APKs attached by hand). **Next:** the rest of the app sign-up UI (plan 0021 step 6: open/request modes, pending and email states). Offered, not approved: `--trusted-proxy`.
- Not done: steps 6 (app sign-up UI + real-device checks incl. nearby R2/R6), 7 (docs), 8 (internet test with the user); nothing pushed.
- Next step: step 6 in `docs/plans/0021-server-https.md`; client calls ready in `crates/mara-sync/src/client.rs` (`signup_mode`, `sign_up`, `verify_email`, `new_code`, `Signed`); sync UI in `app/src/sync/`, Tauri commands in `app/src-tauri/src/sync.rs`.
- Pointers: plan 0021 "Security" + Log; `crates/mara-server/src/limits.rs`, `store.rs`, `lib.rs` (`app`, `session`), `admin.rs` + `admin/`, `internet.rs`, `email.rs`.
- KB: used `home-server-reachability.md`, `local-web-app-security.md:12-36`; added `home-server-reachability.md` (AI_BASE 51c58e6), `rust-axum-servers.md` (babefc8), setup-token note in `local-web-app-security.md` (da2fe1f).
- Gotchas: background tasks from this session may still run (`just server-lan` on :8787, `just run-sync`). Behind a reverse proxy, per-address limits become global.

### 2026-12-06 (nearby sync steps 5–7, done): Claude Code / claude-opus-5-5

- Did: tray option (`app/src-tauri/src/tray.rs`; user OK'd `tray-icon`), Android background service (`plugins/nearby/.../SyncService.kt`, `src/background.rs`), timer rule for one-way reachability (`nearby.rs` `Runtime::run`), ADR 0022, `docs/SYNC-TEST.md` section 5. Emulator: a PC note reached the backgrounded phone; with the switch off it didn't.
- Not done: user's combined test; not pushed (branch `feat/nearby-sync`, `main` 2 ahead of origin).
- Next step: the user runs `docs/SYNC-TEST.md` §1–5; fix findings; ask to push/merge.
- Pointers: `docs/plans/0020-nearby-sync.md` Log; `docs/decisions/0022-nearby-sync.md`.
- KB: added `android-apps.md` "connectedDevice foreground service" (AI_BASE 4e5cf1e).
- Gotchas: the tray's close-button hide and menu are untested (no input tool). Emulator ↔ PC pairing needs the typed address `10.0.2.2:8790` (NAT hides mDNS). Drive the Android webview with `adb forward` + CDP (`docs/dev/ANDROID.md`).

### 2026-12-06 (nearby sync steps 3–5): Claude Code / claude-opus-5-5

- Did: step 3 (`crates/mara-sync/src/peer/` `group.rs`, `link.rs`, `nearby.rs`; rustls+ring, user OK'd; 4-char code + HMAC over both keys instead of a PAKE, user's choice), step 4 (`app/src-tauri/src/nearby.rs`, mdns-sd), step 5 UI (`app/src/sync/panel.ts`). Two-instance check over the inspector: pairing via mDNS, notes both ways, rename, removal.
- Not done: tray option, steps 6–7. Nothing pushed (branch `feat/nearby-sync`; `main` 2 commits ahead of origin).
- Next step: ask the user about Tauri `tray-icon`; then plan 0020 step 6.
- Pointers: `docs/plans/0020-nearby-sync.md` Log (2026-12-06 entries); `app/src-tauri/src/nearby.rs` `Runtime::run`, `browse`.
- KB: searched mDNS / rustls raw public keys: no match; nothing transferable added yet (mdns-sd sighting-before-pairing bug is app logic).
- Gotchas: two instances on one host both work with mDNS; the second gets a random port. A removed device is refused before groups swap, so it only sees "pair again" (it can't learn it was removed). `pkill -f` with a pattern also matches your own shell: use `pkill -x mara-sync`.

### 2026-12-06 (grid guides, nearby sync steps 1–2): Claude Code / claude-opus-5-5

- Did: grid dots → snap guide lines while dragging (dots caused a WebKitGTK drag trail; user confirmed); merged plan 0019 into `main` and pushed (CI green). Planned **nearby sync** (plan 0020, approved: code pairing, one device group, tray option off by default, ask per dependency). Step 1: Android 17 local-network permission (plugin `app/src-tauri/plugins/nearby`; verified on an API 37 emulator, AVD `mara_a17`). Step 2: `mara_sync::peer` exchange + `Note::diff/is_news`, 7 tests.
- Not done: steps 3–7; `main` has 2 unpushed commits (guide lines, docs); branch `feat/nearby-sync` not pushed.
- Next step: plan 0020 step 3 (`crates/mara-sync/src/peer/` keys, group, TLS, pairing); ask before adding `spake2`/`rcgen`.
- Pointers: `docs/plans/0020-nearby-sync.md` Log; `crates/mara-sync/src/peer.rs`; `crates/mara-server/tests/nearby.rs`; `app/src-tauri/src/sync.rs` `is_local_server`, `allow_network`.
- KB: added `android-apps.md` (Android 17 ACCESS_LOCAL_NETWORK; emulator NAT gotcha). Searched: no match for foreground services, mDNS, PAKE.
- Gotchas: a Yjs state vector ignores deletions; every diff carries the whole delete set (see plan Log). Test Android 17 local network with `10.0.2.2`, not the host's LAN IP.

### 2026-12-06 (pinch, grid, export, popover cleanup): Claude Code / claude-opus-5-5

- Did: plan 0019 + ADR 0021 on branch `feat/pinch-grid-export`: pinch (items + groups), grid snapping, PNG/Markdown export, "⋯" note menu; popovers share one style and close rule (sync panel now closes on outside press/Escape). Verified: real WebKitGTK (PNG by eye), Android emulator (both exports through the save dialog, pinch via CDP touch), `just check`.
- Bug fixed on the way: WebKit missed large fresh pictures in the PNG (decodes them only once drawn): `export.ts` `drawSettled`.
- Not done: merge/push (needs the user's OK); not checked on Windows (WebView2 is Chromium, like Android).
- Next step: merge `feat/pinch-grid-export` after the user tries it; then the user's sync test (`docs/SYNC-TEST.md`).
- Pointers: `app/src/export.ts` (`readingOrder`, `notePng`, `drawSettled`); `app/src-tauri/src/export.rs`; `app/tests/ui.test.mjs` "Export and grid snapping" and phone pinch tests; `scripts/dev/wk-eval.mjs --shot`.
- KB: added `browser-canvas-apps.md` (foreignObject PNG export + first-draw gotcha), `tauri-2-apps.md` (Vite `?t=` module copies under inspector eval).
- Gotchas: in the dev app, `import("/src/x.ts")` from wk-eval can be a second module instance (see KB).

### 2026-11-30 (naming, sync test guide): Claude Code / claude-opus-5-5

- Did: plan 0018 closed (100 Markdown boxes render in ~32 ms, real WebKitGTK); the user cleared the 1.0 goal: current builds are betas of mara, 1.0 once sync is finished (forward-looking docs reworded; logs kept). The user didn't know sync existed: wrote `docs/SYNC-TEST.md` + `just server-lan` / `just server-add-user` (commands run first; three wrong statements fixed against the code).
- Not pushed: 6 local commits (CI toolbar fix `07e652b` first) await the user's OK.
- Next step: the user's sync test results (`docs/SYNC-TEST.md` checklist).
- Pointers: `docs/SYNC-TEST.md`; `docs/SELF_HOSTING.md`; `app/src/sync/panel.ts` (connect form); `crates/mara-server/src/lib.rs` (routes).
- KB: nothing transferable.
- Gotchas: on a PC, Mara and Mara Sync share the notes folder, so connecting uploads existing notes.

### 2026-11-30 (release candidates, user feedback): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync): local files (plan 0016 step 3, `files.rs`); release candidates v0.3.0–v0.3.2 (user-approved pushes/tags); from the user's Windows tests: video clicks move, ▶/double-click/K play, text above media, Text button, Markdown live preview (ADR 0019 changed); APKs for v0.3.2 (found + fixed an Android-only compile break, `a6547f7`); CI `android` type-check job.
- Verified: `just check`; real WebKitGTK (video play paths, live preview, file commands); Android emulator (both arm64 APKs start); CI `android` job green. Not verified: native file dialogs (unclickable here), Windows (user). 100 Markdown boxes render in ~32 ms (plan 0018 Log).
- Next step: push `07e652b` and confirm `ci` is green; then the Blocked list.
- Pointers: `docs/STATUS.md` "Blocked"; `.github/workflows/ci.yml` (`android`); `app/src/links.ts` `togglePlay`; `app/src/canvas.ts` `position` (`TEXT_LAYER`), `playButton`.
- KB: added `tauri-2-apps.md` (desktop-only plugin APIs + Android CI check); used `codemirror.md`.
- Gotchas: I watched only the release runs, so `ci` failed unnoticed for 3 pushes: check `gh run list` for every workflow. `pkill -f <pattern>` kills its own shell (pattern in its command line): use `pgrep -x` names. The canvas captures the pointer, so `dblclick`'s target is the canvas: hit-test with `elementsFromPoint`.

### 2026-11-29 (links, media, Markdown, audio): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync): web links (plan 0016, ADR 0018) + opener/dialog plugins; Media button with videos (blob copies; Range; CORS for app origins); Markdown text boxes (plan 0018, ADR 0019; CodeMirror, lazy chunk); audio notes (plan 0017, ADR 0020; WAV recording); CSP fixes (`connect-src mara:`, `style-src 'unsafe-inline'`).
- Verified: `just check`; real WebKitGTK dev and release builds (CSP enforced only in release); Android emulator (typing/Enter with real key events, video/audio playback, recording). Not verified: Windows for any of this; 100-box timing.
- Next step: `docs/plans/0016-url-attachments.md` step 3 (local files, media folder).
- Pointers: `app/src/editor.ts` (Enter binding), `app/src/canvas.ts` `playFromNote`/`editText`/`finishEditing`, `app/src-tauri/src/notes.rs` `serve_blob`, `app/src-tauri/tauri.conf.json` CSP.
- KB: added `tauri-2-apps.md` (custom-scheme media + CORS), new `codemirror.md` (Android Enter, CSP styles, bundle, Yjs undo).
- Gotchas: dev builds don't enforce the CSP: check media/fetch/styles in a release build or on Android; WebKitGTK MediaRecorder WebM misreports duration; my `commit --amend` fallback twice folded work into the previous commit (fixed with soft resets; use a re-stage-and-retry helper instead).

### 2026-11-29 (user requests → plan 0015): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync; UI only): the user tested Windows ("works beautifully") and asked for more colours, rotating drawings, embeds/attachments, Shift-resize; all into 1.0. Plan 0015 done (colour popover, rotate selection, resize tooltip, layering test). Plan 0016 drafted and approved except its dependencies; licence survey for the user (no dependency blocks selling; Mara itself is AGPL).
- Verified: `just check`; real WebKitGTK in-page checks (`wk-eval.mjs`) of the popover and selection rotation. Not verified: Android for plan 0015.
- Next step: `docs/plans/0016-url-attachments.md` step 1 after the dependency OK.
- Pointers: `app/src/colorpanel.ts`; `app/src/canvas.ts` `startTurn`/`previewTurn` and gesture `turn`; `app/src/ink.ts` `rotateStrokes`.
- KB: nothing transferable.
- Later topic (user, 2026-11-29): a hosting-as-a-service strategy kept separate from the core app (size limits, abuse by people piling up data). Plans 0017 (audio) and 0018 (Markdown) approved and built the same day. Gotchas: the user wants in-app popovers, not native windows (memory); desktop screenshots capture private windows, so check in-page instead.

### 2026-11-29 (after the power cut): Claude Code / claude-opus-5-5

- Did: the user said "continue unattended" again; taken as approval of plans 0013 and 0014 with the recommended answers (ADRs 0016, 0017 marked *proposed*). 0013 steps 4–5: `scripts/sign-apk.sh`, `just android-release-key`, Android job in `release.yml` (runs only with secrets). Plan 0014 done: bend handle, `app/src/arc.ts` (builds: mara, mara-sync).
- Verified: `just check` passes (11 new UI checks); arcs checked in the real WebKitGTK app and on the Android emulator (screenshots); sign script tested with the debug key and a throwaway key. Not verified: any CI run, Windows.
- Then (user approved push): `v0.2.0` tagged; release run 46300765799 passed first time; CI-built AppImage and server checked locally (plan 0013 Log).
- Next step: user actions in "Start here" bullet 1.
- Pointers: `docs/plans/0013-release-packaging.md` step 6; `docs/plans/0014-text-on-a-path.md` Log; `docs/decisions/0017-text-on-an-arc.md`.
- KB: none matched release signing; added `tauri-2-apps.md` entry on post-build APK signing in CI.
- Gotchas: the box width as arc width looked wrong in the real app (text length now sets the arc); bend drag must use screen pixels (zoom); full-screen `spectacle` captures other windows, so crop to the app.

### 2026-11-29 (release packaging): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync, mara-server): plan 0013 steps 1–3 done ahead of approval (local, independent of its questions): one version source + `just version`, bundle metadata, `release.yml` (draft release on `v*` tags), README install section. Drafted plan 0014 (text on a path).
- Verified: `just build` makes deb/rpm/AppImage for both apps; both `.deb`s install side by side; the Mara Sync AppImage launches (isolated `XDG_DATA_HOME`). `just check` passes. Not verified: `release.yml` has never run (needs a push). Windows and Android pass `cargo check` (plan 0013 Log), but have not been linked or run.
- Next step: the user's answers in `docs/plans/0013-release-packaging.md` "Risks and open questions" and `docs/plans/0014-text-on-a-path.md`; then 0013 step 4 (Android signing) and an ADR for distribution.
- Pointers: `.github/workflows/release.yml`; `docs/dev/WORKFLOW.md` "Release builds"; `app/src-tauri/tauri.conf.json` `bundle`.
- KB: no match for packaging; nothing added yet (add after the workflow first runs).
- Gotchas: the second `tauri build` clears `bundle/appimage/`; AppImage ~102 MB vs `.deb` 2.85 MB.
