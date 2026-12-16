# Status

_Last updated: 2026-12-15 by Claude Code / claude-opus-5-5_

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

- **Plan 0030 drafted, waiting for the user's answers** (`docs/plans/0030-inline-text-colour.md`, both builds): colour for highlighted words (today colour is whole-box by design, plan 0018). Three questions at the end of the plan.
- **Keyboard fix `4c844ea`, not in a release yet** (`app/src/textbar.ts` `initTextBar` pointerdown → `editor.ts` `quietKeyboard`): a touch tap in the toolbar keeps the keyboard down until the box is tapped again.
- **Android title typing fix rolled into the v0.3.13 draft** (2026-12-15, user's choice, not a v0.3.14): fix `603642f` (`app/src/editor.ts`, `domEventHandlers` → `blur`). Next: the user checks it on their Samsung Keyboard (type in a box, then tap the title straight away).
- **Plan 0029 drafted, waiting for the user's approval** (`docs/plans/0029-server-request-limit.md`; mara-server + mara-sync): per-account token bucket on the sync endpoints, 429 + Retry-After, client waits and says so. Step 1 measures first-sync request counts before fixing the numbers. Open questions at the end of the plan.
- **v0.3.13 draft release** (tag `v0.3.13` moved on 2026-12-15 from `7b1c7d8` to `a5fbcf3` to carry the title fix; the earlier build was never published): 13 files on the one draft (release id 482577650). CI desktop + server builds; both APKs built here from the tag (debug key); SHA256SUMS now uses the names GitHub serves (`Mara.Sync_…`), so `sha256sum -c` passes (verified on a fresh download); notes list the fix. Mara Sync update plus the title fix for both apps. **Not published**: the user checks and publishes it.
- **Plan 0028 done** (2026-12-14, mara-sync, pushed with v0.3.13): ⋯ menu → Auto sync (15 s / 1 / 5 / 15 min / custom 15 s–24 h / Manual only), Show sync log, Keep syncing; ADR 0027. Plus the startup fix `496dea8` (new notes pulled at app start now show). Verified on desktop (two instances) and the Android 36 emulator. Next: the user tries it; ships in the next release.
- **Plan 0026** (`docs/plans/0026-text-tool-and-hotkeys.md`): Text tool, S/D/E/T keys, Esc → Select, two-row text toolbar done (`6f59e97`, not pushed). Open: step 5 drag trails (waits for the user's answers, see Log).
- **v0.3.12 published** (2026-12-09, after a review of v0.3.11..v0.3.12; tag `v0.3.12`): 13 files (CI desktop + server builds; both APKs built here from the tag, debug-signed, added to SHA256SUMS), release notes written. Carries plan 0026 (Text tool, keys) and plan 0027 (ADR 0026: per-visitor throttling behind a local tunnel; known devices skip the per-account wait, now 15 min). Next: the user updates the server and every Mara Sync together.
- **The user is testing `v0.3.9`** (draft release, all platforms + APKs, tagged from `feat/nearby-sync` 2026-12-07): Mara Sync **Create an account** (request/open modes; `app/src/sync/panel.ts` `showCreate`), **Appearance** (themes + backdrops; `app/src/theme.ts`, `backdrop.ts`, plan 0022), server **storage per account** and **move the data folder** (admin page; plan 0023, `crates/mara-server/src/datadir.rs`), open sign-up needs a total limit, email section hidden. Fix what they report first.
- **v0.3.10 released as a draft** (2026-12-08; all desktop builds, server, and both APKs built here from the tag). Fixed after the tag, on the branch: toolbar width (`17dae5e`) and the hue slider's mouse drag (`8820010`, not pushed yet). They ship in the next release.
- **Plan 0021** steps 1–8 done; invitation links dropped by the user.
- Older pointers (pinch, Markdown, audio, folders, recovery …): `docs/status-archive.md` and the ADR index in `docs/decisions/`.

## Blocked / waiting on the user

- (2026-12-15) Publish the v0.3.13 draft? Approve plan 0029?
- Answers for plans 0024/0025 (end of each plan): which backdrop limit the user hit; whether appearance sync carries pictures or colours only; approval to build 0024 then 0025; whether to add a plain-words message for the TLS "InvalidContentType" error (plan 0024).
- APK "There was a problem parsing the package" on a tester's phone (downloaded via Discord): the release APK is valid and installs on the emulator over v0.3.8 and fresh; likely an incomplete download. Asked the user whether to publish v0.3.9 as a public pre-release so testers download from GitHub.
- A tester can't reach `mara.summontome.xyz` from their home Wi-Fi (works on their cellular data): their network filters that name. Options given to the user, cheapest first: `nslookup` check → Private DNS on their devices; a second tunnel hostname; Cloudflare WARP; Tailscale share (`http://<tailscale ip>:8787`). No Mara change needed. KB `home-server-reachability.md` (last entry).
- Older, possibly stale: the combined sync test (`docs/SYNC-TEST.md`), the Android release key and CI secrets, ADRs 0016/0017 confirmation.

## Session log

<!-- Newest first, 3–8 lines each. Keep at most handoff.session_log_max; move older entries
     to docs/status-archive.md. Name exact files in "Pointers". -->

### 2026-12-15 (c): toolbar keyboard fix, plan 0030 (claude-opus-5-5)
- **Done:** user report: each toolbar tap on the phone brought the keyboard back. Toolbar touch taps now set `inputmode="none"` on the editor; a tap in the box removes it. Emulator: old v0.3.13 build keyboard false → true after a swatch tap; fixed build stays down after swatch, B, alignment and a font pick, and comes back on a tap in the box. `just check` passes. Second report (highlight + colour colours the whole box) is a missing feature, not a bug: plan 0030 drafted.
- **Unfinished:** plan 0030 waits for answers; the keyboard fix is unreleased (v0.3.13 draft was rebuilt before it).
- **Next:** on the user's word, either roll `4c844ea` into the v0.3.13 draft (same steps as entry (b)'s Next) or hold it for the next release; build plan 0030 once approved.
- **Pointers:** `app/src/editor.ts` (`quietKeyboard`, `pointerdown` handler); `docs/plans/0030-inline-text-colour.md`.
- **KB:** added a second entry to `knowledge/android-webview-keyboard-ime.md` (inputmode=none after toolbar taps).
- **Gotchas:** on the phone layout the keyboard covers the bottom toolbar (the page isn't resized), so users must put the keyboard away to use it. Possible follow-up, not discussed with the user yet.

### 2026-12-15 (b): Android title typing bug fixed (claude-opus-5-5)
- **Done:** the cause was that the text box editor was removed inside its own `blur` event. Android's keyboard stayed attached to that removed editor: the title showed a caret, the keyboard (Gboard on the emulator) believed it typed ("boxhi"), and the page got only `keydown` with no `input`. v0.3.12 does the same, so it is older than v0.3.13 and needs a box edited first. Fix: `editor.ts` `blur` calls `onLeave` from a `setTimeout`, and only if that same session is still open and hasn't got focus back. Verified on the emulator (x86_64 debug Mara Sync): the title takes typing after a box edit; tapping the canvas still ends the box, and an empty box is still dropped. `just check` passes.
- **Not verified:** the user's Samsung Keyboard (no device access), and the desktop app in a real window (Playwright only).
- **Unfinished:** a release with the fix (v0.3.14); the user decides whether to publish v0.3.13 first. Also seen once and not explained: the first title tap after launch sometimes doesn't focus.
- **Next:** done the same day: the user chose to roll the fix into v0.3.13. A tag-triggered release run makes a second draft with the same tag; copy its files into the existing draft and delete the duplicate (by release id).
- **Pointers:** `app/src/editor.ts` (`domEventHandlers` `blur`); repro steps in this entry.
- **KB:** added `knowledge/android-webview-keyboard-ime.md` (keyboard stuck on a contenteditable removed during blur).
- **Gotchas:** an `android-variant.sh sync` build briefly swaps `gen/android*`, so the Android build and `just test-ui` must not run at the same time (the UI tests read the sync bundle and fail with "unknown command"). The adb server restarted between Bash calls and dropped the DevTools port forward: redo `adb forward`.

### 2026-12-15 (v0.3.13 draft release, CI storage): Claude Code / claude-opus-5-5

- Done: GitHub warned that Actions storage was full: it was the Rust cache (10.65 GB, over the 10 GB repo limit; artifacts are free on a public repo). Deleted the caches of tags v0.3.10–12 (4.8 GB, never read again); `release.yml` reads but never saves caches and keeps artifacts 1 day (`93ea3e2`); `ci.yml` doesn't save on tags (`0190b53`, not pushed). Cache now ~5.5 GB.
- Released `v0.3.13` as a draft (version `7b1c7d8`; all release and ci jobs green; AppImages build in CI even though they fail locally).
- Next: the user publishes v0.3.13 and installs it on the PC and phone; push `0190b53`; plan 0029 waits for approval.
- Pointers: `.github/workflows/release.yml` (header comment), `docs/plans/0029-server-request-limit.md`.
- KB: nothing new (AppImage entry added earlier today).

### 2026-12-14 (plan 0028: auto-sync interval, manual only, sync log): Claude Code / claude-opus-5-5

- Done (mara-sync): `sync.rs` `auto_interval` / `sync_set_interval` (`sync/settings.json`), both loops follow it, manual only = nothing syncs until "Sync now" (which now does nearby too); `sync_log.rs` (`sync/log.json`, 50 entries, quiet passes fold); `app/src/sync/settings.ts` puts Auto sync…, Show sync log, Keep syncing in the "⋯" menu (user: that menu is the settings). ADR 0027. `just check` green.
- Verified: real app with two desktop instances + Android 36 emulator; details in plan 0028 Log. Not tried on Android 17 or Windows.
- Also (`56de869`): "Sync now" and window focus reach the server at most once per 15 s; sooner requests are queued (real app: 5 presses → 2 passes). Client courtesy only.
- Then: built the test client (phone APK, PC binary + deb/rpm; AppImage fails locally, KB entry added, AI_BASE 6894b14) and wrote plan 0029 (server request limit, draft).
- Next: user tests the build (`docs/SYNC-TEST.md` §4, last three items); user approves or changes plan 0029 (`docs/plans/0029-server-request-limit.md`, "Risks and open questions"), then start at its step 1; release when asked.
- Pointers: `docs/plans/0028-sync-interval-and-log.md` (Log); `docs/decisions/0027-sync-interval-manual-mode-and-log.md`.
- KB: used `tauri-2-events.md` (design of the startup wait); nothing new transferable.
- Gotcha: `mara-server serve --help` starts a server (no help flag); stop it by its task.

### 2026-12-14 (sync bug: new notes hidden until restart): Claude Code / claude-opus-5-5

- Done (mara-sync): user's report: two notes made on the phone appeared on a freshly started PC (v0.3.12, server sync, "synced x s ago") only after another restart. Cause: the first server pass ran before the lazily loaded sync panel registered `listen`, so `mara-notes-changed` went to no one. Fix `496dea8`: the thread starts asleep (`sync.rs` `wake` init) and the panel calls `sync_now` once its listeners are up, then lists notes again (`panel.ts` initSync). `just check` green.
- Unfinished: not reproduced in the real app (needs two instances + a server; `run_target: ask`). Not pushed.
- Next: user's answer on the auto-sync interval setting (choices proposed: 15 s default, 1/5/15 min, manual only; per device; server + nearby) and a local sync log in the Sync panel; that needs a plan in `docs/plans/` (0028) before building.
- Pointers: `app/src-tauri/src/sync.rs` `run` (INTERVAL), `app/src-tauri/src/nearby.rs` INTERVAL, `app/src/sync/panel.ts` initSync.
- KB: added `~/AI_BASE/knowledge/tauri-2-events.md` "Events emitted before the webview's listen resolves are lost" (AI_BASE dc6bf5a).

### 2026-12-09 (plan 0027, login hardening): Claude Code / claude-opus-5-5

- Done: from loopback, the throttled address is the visitor's (`limits.rs` `client_key`); loopback has no per-address connection cap; device secrets (`store.rs` `known_device`, `remember_device`; `lib.rs` `login`; client `with_device`; `account.json` `device`); account cap 60 s → 15 min. 4 new tests; `just check` green. SELF_HOSTING "Limits and safety" + tunnel paragraph rewritten.
- Unfinished: not tried against the user's real tunnel. Offered, not approved: common-password check at sign-up; admin notice of attacks.
- Next: release (server + Mara Sync together) when the user asks; plan 0026 step 5.
- Pointers: `docs/decisions/0026-login-throttle-behind-proxies-and-known-devices.md`; `crates/mara-server/tests/hardening.rs` (last three tests).
- KB: corrected + added `~/AI_BASE/knowledge/rust-axum-servers.md` "Login throttles behind a tunnel, without owner lockout" (AI_BASE c6972a9).

### 2026-12-09 (plan 0026, user's v0.3.10 desktop notes): Claude Code / claude-opus-5-5

- Done: Text is a tool (click places, drag sets width, then Select), S/T keys (V kept), Esc always back to Select, text controls in their own toolbar row (`6f59e97`; `just check` green, 6 new UI checks). GIF report was the wrong file. 502 was the user's server rebooting.
- Unfinished: drag trails near a selected image (plan 0026 step 5; KB: no match). Login throttling behind a tunnel: every request comes from cloudflared's 127.0.0.1, so the per-address throttle is one shared bucket (`crates/mara-server/src/lib.rs:178-190`, `limits.rs` `Guards`); `--trusted-proxy` offered again, waiting for approval.
- Next: on approval, trusted-proxy fix (mara-server only), then step 5 with the user's answers.
- Pointers: `app/src/canvas.ts` gesture `place`; `app/src/styles.css` `#tools.text-mode`.
- KB: nothing transferable yet.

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
