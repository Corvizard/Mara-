# Status archive

Older session-log entries moved out of `docs/STATUS.md` when it reaches
`handoff.session_log_max` (see `AGENT_SETTINGS.md`). Newest first, same entry format as
`STATUS.md`. Move entries here verbatim; do not rewrite history.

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

### 2026-11-29 (text styling): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync): plan 0012 done (the user said "continue unattended", goal version 1.0; taken as plan approval). Style keys on text items (defaults never stored), toolbar text mode, installed-font picker, four bundled OFL fonts, ADR 0015.
- Verified: `just check` passes (new UI tests: each control, multi-box, undo, copies, empty-box styling, picker, missing font). Real WebKitGTK via `wk-eval.mjs`: fonts load from the app, `list_fonts` 340 families / 183 ms, screenshot checked. Size: +74 KB binary (fontdb) + 365 KB fonts. Android emulator later: bundled fonts render; installed fonts turned off there (WebView cannot use them by name; ADR 0015). Not verified: Windows.
- Next step: roadmap item 4 (release packaging): plan in `docs/plans/`; or inline rich text if the user prefers.
- Pointers: `app/src/canvas.ts` "text styling (plan 0012)" section and `render()`; `app/src/textbar.ts` `refresh`, `openPicker`; `app/tests/ui.test.mjs` "Text styling" block.
- KB: no match before; added `fonts-listing.md` (fontdb has no Android branch; Android WebView cannot use system fonts by name).
- Gotchas: Enter in the font search must `preventDefault`, or it types a newline into the box that gets focus back. Toolbar buttons keep focus off themselves (`pointerdown` preventDefault); a blur into `#text-tools`/`#font-panel` doesn't drop an empty new box.

### 2026-11-28 (canvas editing): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync): plan 0011 done. Selection of items and strokes, group moves, nudge, clipboard (`app/src/clipboard.ts`), zoom keys and readout, Ctrl+N, Ctrl+\ and Ctrl+F, empty hint. Commits `0e05bf4`, `18acd30` (caret-copy fix after the user's test).
- Verified: `just check` passes. Real WebKitGTK: copy reaches the system clipboard (`wl-paste`), duplicate and zoom work. **The user tested pasting: all pastes work.**
- Next step: roadmap item 3 (text styling, whole box): write `docs/plans/0012-text-styling.md` from `TEMPLATE.md`; start at `app/src/text.ts` and `app/src/canvas.ts` `makeEl`.
- Pointers: `app/src/canvas.ts` "selection" and "clipboard support" sections, `app/src/clipboard.ts`, `app/src/ink.ts` "selection" section.
- KB: nothing new (clipboard via `execCommand` in the key handler is noted in the plan Log; WebKit-specific confirmation only).
- Gotchas: strokes move by delete+insert in the Y.Array, so two devices moving the *same* stroke at once can leave two copies. Observers for items and strokes can run in either order after one transaction.

### 2026-11-28 (note list + folders): Claude Code / claude-opus-5-5

- Did (builds: mara, mara-sync): polish pass with the user produced the desktop roadmap (STATUS Next up). Plan 0010 done: `index.tsv` cache, last-edited sort, folders in note meta (ADR 0014), search, window title. Phone header fix earlier (`a4552b4`). Commits `129f519`, `5c231df`, `f4e67df`.
- Verified: `just check` passes (new core, two-device and UI tests); real webview via `wk-eval.mjs` (folder create/move/rename/delete, set_title, cache on disk). Not verified: Windows, Android (deferred by the user until desktop is final).
- Next step: Next-up roadmap item 2 (canvas editing + shortcuts): write its plan in `docs/plans/0011-…` from `TEMPLATE.md`; start from `app/src/canvas.ts` (`select`, `canvasKey`) and `app/src/main.ts` (keydown handler).
- Pointers: `app/src/sidebar.ts` (`render`, `moveNote`, `toggleFolder`), `crates/mara-core/src/store.rs` (`list`, `mark_edited`, `set_folder`), `app/src-tauri/src/notes.rs` (folder commands).
- KB: added `web-ui-gotchas.md` (flex input min-width; redraw kills dblclick).
- Gotchas: moving the *open* note must go through `NoteDoc.folder` then `await flushed()` before reloading the list. `getCurrentWindow()` throws synchronously outside Tauri, so guard it.

### 2026-11-28 (Android sync package): Claude Code / claude-opus-5-5

- Did (builds: mara-sync, mara): plan 0009 done. `org.mara.sync` package through `scripts/android-variant.sh` (second generated project swapped in by rename) and `just apk-sync` / `apk-sync-emu`. Release mara drops INTERNET; release mara-sync allows http. Phone header fix `a4552b4` (the title pushed the buttons off screen, in both builds). Commits `a4552b4`, `ece2537`.
- Verified: `just check` passes. Emulator: both packages installed; encrypted sync over `http://10.0.2.2` both ways with a desktop instance; no plaintext on the server; release mara runs and saves without INTERNET; release mara-sync synced over http on launch. Not verified: real phone hardware.
- Next step: Next-up item 1 (send both APKs); then plan Folders (Next-up item 2; start from `docs/PROJECT.md` goals).
- Pointers: `scripts/android-variant.sh` (`prepare`, `sync`), `justfile` (`android-prepare`, `apk-sync`), `docs/dev/ANDROID.md` "Two packages".
- KB: added `tauri-2-apps.md` "Two Android packages (identifiers) from one Tauri app" and "Drive an Android WebView (debug build) from the host".
- Gotchas: `TAURI_ANDROID_PROJECT_PATH` is not read by `tauri android init`. Playwright `connectOverCDP` fails on Android WebView (use raw CDP). A hard-killed swap leaves `gen/android-mara-parked`; the script prints the fix.

### 2026-11-27 (sync phase 3): Claude Code / claude-opus-5-5

- Did (builds: mara-sync, mara-server): plan 0008 done. The previous session's uncommitted steps 1–5 needed only `cargo fmt`, and their tests passed. Added step 6 (app commands + panel) and step 7 (ADR 0013, SELF_HOSTING, ARCHITECTURE). Commits `b2c5715`, `2d1b5f0`.
- Verified: `just check` passes (incl. two-device password/recovery/compaction tests, boundary). Real app: two `mara-sync` instances driven through the WebKit remote inspector (new `scripts/dev/wk-eval.mjs`, docs/dev/WORKFLOW.md "Real webview"), covering every flow plus compaction (plan 0008 Log). Not verified: Android (no mara-sync package yet).
- Next step: Next-up item 1 (phone test), then item 2 (mara-sync Android package; ADR 0007).
- Pointers: `app/src/sync/panel.ts` (`showChangePassword`, `showNewRecoveryCode`, `showRecover`), `app/src-tauri/src/sync.rs` (new commands at the end).
- KB: added `tauri-2-apps.md` "Drive the real Linux webview without WebDriver" (Arch has no WebKitWebDriver; WebKit's `Runtime.evaluate` ignores `awaitPromise`).
- Gotchas: `render()` runs on every sync status event; forms must set `subview` or they're wiped. After a password change, other devices show "wrong username or password" until reconnected (by design).
### 2026-11-26 (page size + fit): Claude Code / claude-opus-5-5

- Did (build: mara): plan 0007 steps 1–6, ADR 0012. `meta.page` per note; clamping of move/resize/rotate/create/paste/ink/pan; dimming of items left outside; Fit button + `F`; fit on open on phones. Commit `e982c93`.
- Verified: `just check` passes; 14 new UI checks, mutation-checked (6 fail with clamping and fit disabled).
- Verified on Android emulator (release APK, adb touch): fit on open, A4 preset, edge clamping of items and ink, pan limit, persistence. Desktop WebKitGTK: smoke only (starts, buttons show); no input driver there.
- Next step: user's phone test of APK v3; then Next-up item 2.
- Pointers: `app/src/canvas.ts` (page section, `applyView` clamp), `app/src/page.ts`, `app/tests/ui.test.mjs` ("Page size" block, phone fit check).
- Gotchas: fit on open moved the phone test's item on-screen; the old "drag left first" step was removed. Text boxes that grow while typing can extend past the page bottom (by design, ADR 0012).

### 2026-11-21 (rotation + phone fixes): Claude Code / claude-opus-5-5

- Did (build: mara): item rotation (`r` field; round handle, Shift = 15° on desktop; two-finger twist starting on an item; resize follows rotated axes); two-finger pan/pinch; phone note list closes on outside tap (`main.ts::initSidebarDismiss`). Commit `56cd633`; APK v2 sent.
- Verified: Playwright desktop + phone page with real CDP multi-touch; emulator: list dismiss and handle rotation on the arm64 APK.
- Not verified: twist/two-finger pan on real Android hardware.
- Next step: user's phone feedback; then the Next-up list above.
- Pointers: `app/src/canvas.ts` (gesture handling, `position()`, `snapAngle`), `app/tests/ui.test.mjs` (`openPage`, phone tests).
- Gotchas: CDP touch tests must first bring the item on-screen (phone width hides desktop-placed items); emulator `adb input` is single-touch only.

### 2026-11-20 (phone APK + phase 2): Claude Code / claude-opus-5-5

- Did: touch buttons (undo/redo/delete), Android photo-picker fix, signed release test APK (sent); plan 0006 encrypted accounts (keys, codec, server key, engine in server IDs, app switch), ADR 0011.
- Bugs fixed: Android picked files readable only once; stale enabled Delete after the selection vanished.
- Next step: user's phone feedback; phase 3 plan.
- Pointers: `crates/mara-sync/src/{codec,keys,client}.rs`, `engine.rs::sync_once`, `crates/mara-server/tests/two_devices.rs`, `justfile` (`apk-test`).
- Gotchas: the plaintext scan must include file *names*; a test that can't fail proves nothing (mutation-check it).

### 2026-11-20 (sync phase 1): Claude Code / claude-opus-5-5

- Did: plan 0005 (builds: mara-sync, mara-server): server, client, engine, app sync thread + panel, UI-bundle boundary check, ADR 0010, SELF_HOSTING.md.
- Bugs fixed: stale server list undid local deletes; fresh notes re-sent their blank record.
- Unfinished: Android mara-sync (packaging decision); hands-on test by the user.
- Next step: user feedback; Android packaging decision; phase 2 plan.
- Pointers: `crates/mara-sync/src/engine.rs` (`sync_once`), `crates/mara-server/src/store.rs`, `app/src-tauri/src/sync.rs`, `crates/mara-server/tests/two_devices.rs`.
- Gotchas: never fetch yrs root types inside a write txn (bit twice); never `pkill -f` with a pattern that also appears in your own command line.
### 2026-11-20 (images + Android): Claude Code / claude-opus-5-5

- Did: plan 0003 (build: mara): container format, NoteFile, `add_blob`, `mara://` handler, image items (paste/drop/button), ADR 0009. Installed gh (signed in), Android NDK/targets/env; Android APK runs; phone layout.
- Bugs found and fixed: test-helper deadlock in yrs; `convertFileSrc` %2F (real app only); Android IPC delivers bytes as JSON (all Android edits were lost).
- Next step: user feedback; draft sync phase-1 plan.
- Pointers: plan 0003 Log, `app/src-tauri/src/notes.rs` (`body_bytes`, `serve_blob`), `crates/mara-core/src/{container,file}.rs`, `docs/dev/ANDROID.md`.
- Gotchas: never call `get_or_insert_*` inside an open yrs write txn; verify on the real webview and on Android, since the stand-in and desktop hide platform IPC differences.

### 2026-11-20 (canvas v1): Claude Code / claude-opus-5-5

- Did: plan 0002 (build: mara): NoteStore + IPC commands + autosave in Rust; Yjs canvas UI (text, ink, pan/zoom, undo); ADR 0008. Fixed undo merging distinct actions.
- Unfinished: hands-on test by the user. UI test now in repo (`app/tests/ui.test.mjs`, `just test-ui`).
- Next step: user feedback, then media format plan.
- Pointers: `app/src/canvas.ts`, `app/src-tauri/src/notes.rs`, `crates/mara-core/src/store.rs`, plan 0002 Log.
- Gotchas: Yjs UndoManager groups edits within 500 ms; call `endStep()` after each action. Tauri's per-app-ID data dir would split mara/mara-sync notes; use `data_dir()/mara`.

### 2026-11-20 (later): Claude Code / claude-opus-5-5

- Did: ADRs 0006 (optional invisible encryption), 0007 (mara / mara-sync / mara-server, developed in parallel; yrs stays in mara); LICENSE + README; GitHub remote `Corvizard/Mara-` over SSH; drafted scaffold plan.
- Unfinished: scaffold plan awaits approval.
- Next step: on approval, execute `docs/plans/0001-scaffold.md` steps 1–7.
- Pointers: `docs/plans/0001-scaffold.md`, `docs/decisions/0007-local-and-sync-builds.md`.
- Gotchas: Rust is Arch's package (no rustup), so Android targets need rustup; Android NDK not installed. HTTPS git remote has no credentials; use SSH.

### 2026-11-20 — Claude Code / claude-opus-5-5

- Did: adopted AI_BASE (`--dev`), installed pre-commit, ran intake; wrote brief and ADRs 0001–0005; imported/adopted sibling cavnit for reuse.
- Unfinished: no code; justfile recipes are still placeholders.
- Next step: LICENSE + README, then a scaffold plan.
- Pointers: `docs/PROJECT.md`, `docs/decisions/`, `AGENTS.md` §1 and §10.
- Gotchas: KB had no relevant topics; record new lessons as they come.
