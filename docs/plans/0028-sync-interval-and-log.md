# Plan: Sync interval setting and sync log

- status: done (approved by the user 2026-12-14; built and verified the same day)
- owner: Claude Code / claude-opus-5-5 · created: 2026-12-14
- build: **mara-sync** only (desktop + Android). `mara` and `mara-server` unchanged.

## Goal

1. The user chooses how often this device checks for changes: 15 s (default, today's
   behaviour), 1 min, 5 min, 15 min, a custom value, or manual only. One setting per device,
   for server and nearby sync both.
2. A local **sync log** (recent passes: when, with what, notes in/out, error) that the user
   can show from the settings. Hidden by default.

Asked by the user on 2026-12-14, after a bug the log would have shown at once (new notes
hidden until restart; fixed in `496dea8`).

## Context and constraints

- Today: server pass every 15 s, 2 s after a local edit, on window focus, on "Sync now"
  (`app/src-tauri/src/sync.rs` `INTERVAL`, `EDIT_DELAY`, `run`); nearby every 15 s and after
  an edit (`app/src-tauri/src/nearby.rs` `INTERVAL`, `run`).
- The setting lives in Rust (a file in the sync folder), not in the webview, because the
  tray (desktop) and the background service (Android) sync with no window.
- Minimal: no new dependency. Privacy: the log stays on the device and holds no note titles,
  contents or IDs, only counts, times, the server's host and nearby device names.
- Every Sync-panel change stays in `app/src/sync/` (boundary rule).

## Prior art

- KB: `~/AI_BASE/knowledge/tauri-2-events.md` (lost startup emits): the log and settings UI
  must not rely on events sent before `listen` resolves (read state with a command instead).
- KB: `android-apps.md:45-66` (foreground service keeps the Rust thread alive): unchanged; a
  longer interval only means fewer wakeups.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Server loop | `app/src-tauri/src/sync.rs` `run`, `nudge`, `sync_now`, `Shared` | interval, manual mode, log entries |
| Nearby loop | `app/src-tauri/src/nearby.rs` `run`, `nudge`, `record` | same, plus its "who calls" rule |
| Settings file pattern | `app/src-tauri/src/tray.rs` `start`, `sync_background` | how a per-device sync setting is stored today |
| Commands | `app/src-tauri/src/lib.rs` invoke handler list | register new commands |
| UI | `app/src/sync/panel.ts` `render`, `trayOption`; `panel.css`; `app/index.html` `#more-panel`; `app/src/notemenu.ts` (`grid-toggle` pattern) | menu items, interval popover, the log |
| Docs | `docs/ARCHITECTURE.md` (nearby paragraph, "every 15 s"), `docs/SYNC-TEST.md:113-117` | say "at the chosen interval" |

## Approach

**Setting.** `sync/settings.json` on the device: `{ "interval": <seconds> }`, where `0`
means manual only. A missing file means 15 s. Custom values are clamped to **15 s–24 h**.
The UI offers presets, plus "Custom…" with a number and a unit (seconds / minutes / hours).
Commands are `sync_settings_get` and `sync_settings_set`. Saving wakes both loops so a new
interval takes effect at once.

**What each mode does:**

| | Timer | 2 s after an edit | Window focus | "Sync now" |
|---|---|---|---|---|
| Interval (any) | every N | yes | yes | yes |
| Manual only | no | **no** | no | yes (server **and** nearby) |

- In manual mode, nearby devices that call *this* device are still answered: they chose
  to sync. Refusing them would make their syncs fail and look broken.
- Nearby pairs end up syncing at the **faster** of the two devices' settings, because either
  side may call. The "lower key calls, the other waits" rule uses each device's own interval
  for "recently" (`2 × interval`). In manual mode the device never calls on the timer.
- "Sync now" today wakes only the server loop. It will wake nearby too, so manual mode has
  one button for everything.

**Log.** Rust keeps the last **50** passes in `sync/log.json` (written after each pass; a
failed write costs only the log). Each entry holds: unix time, `server` or the nearby device's
name, notes pulled / created / deleted / pushed, records in/out, error text. It is recorded
always, so turning the log on shows what already happened, including before a restart (the
evidence this bug's restart erased). Command: `sync_log` reads it. The UI refreshes it on
`mara-sync-status` / `mara-nearby-status` while shown. **Clear** empties it.

**UI: the header's "⋯" menu is the settings** (user, 2026-12-14: "that is settings, for
now"; not in the Sync panel). Mara Sync adds a group of items under an `<hr />` after
Appearance… (`app/index.html` `#more-panel`):
- **Auto sync: every 15 s…**: the label shows the current choice; it opens a small popover
  (`.panel` + `dismissable`, like Page size…) with the presets, "Custom…" (number + unit)
  and "Manual only"
- **Show sync log**: `menuitemcheckbox` like Snap to grid (off; per device, `localStorage`)
- **Keep syncing in the tray / in the background**: `menuitemcheckbox`, moved out of the
  Sync panel

Mara Sync only: `app/src/sync/settings.ts` inserts the items and the popover at start-up
(`initSync`), so the `mara` bundle has neither (boundary rule).

The Sync panel keeps only status and actions. With "Show sync log" on, a compact list
appears at its bottom ("2 min ago · server · 2 new, 0 sent"); errors in the warning colour.
Off: the panel looks as it does today, minus the tray checkbox.

## Steps

- [x] 1. `sync.rs`: settings file + `sync_settings_get/set`; loop uses the interval; manual
  mode skips the timer, edit nudges and focus; `sync_now` also wakes nearby. Rust unit tests:
  clamp/parse, missing file = 15 s. (`sync.rs`, `lib.rs`)
- [x] 2. `nearby.rs`: interval from the setting (shared reader), manual mode, `recent` uses
  it. (`nearby.rs`)
- [x] 3. Log: a small module `app/src-tauri/src/sync_log.rs` (ring of 50, load/append/clear,
  JSON); entries written by both loops; command `sync_log`, `sync_log_clear`. Unit tests:
  ring keeps the newest 50, survives reload, a damaged file starts empty.
- [x] 4. UI: new `app/src/sync/settings.ts` adds the "⋯" menu items and the interval
  popover (custom value); log list in the Sync panel when shown; tray option moved out of
  the panel. (`settings.ts`, `panel.ts`, `panel.css`)
- [x] 5. Docs: ARCHITECTURE nearby/server paragraphs, SYNC-TEST timing lines, ADR 0027 (manual
  mode semantics, faster-of-two rule, log contents and privacy).
- [x] 6. Verify (below), `just check`, commit per step, STATUS handoff.

## Verification

- `just check` (Rust tests from steps 1–3; boundary check confirms `mara` has none of it).
- Real app, two desktop instances (`MARA_DATA_DIR`) against `just server`, driven with
  `scripts/dev/wk-eval.mjs`: 1 min interval, then a note made on A reaches B within ~1 min,
  not 15 s; manual mode: nothing moves until "Sync now"; the log lists both passes with the
  right counts, survives a restart, Clear empties it.
- Android emulator: the setting persists, the background service honours it (one pass with
  a 1 min interval, checked in the log).

## Risks and open questions

- Answered by the user (2026-12-14): presets + custom value; log hidden by default, toggled
  in settings.
- Settled by the user (2026-12-14): every sync setting is in the "⋯" menu, including
  "Keep syncing…".
- Settled by the user (2026-12-14): manual only also stops the 2 s push after an edit.
- Custom minimum 15 s: lower adds server load and battery for no gain, because edits already
  go out after 2 s.

## Log

- 2026-12-14: drafted after the user's answers; settings moved to the "⋯" menu (user).
- 2026-12-14: approved and built (`553233a` Rust, `22a1d56` UI, `a76f34e` popover fixes,
  `cdfc2a8` ADR 0027 + docs). `just check` green (5 new Rust tests). **Real app**, two
  desktop instances (scratch server :8799, `wk-eval.mjs`): 1 min on B → A's note arrived
  after 46 s, one pass in B's log; Manual only → nothing for 75 s, not even on a focus
  event, and B's title edit stayed on B; Sync now → both ways; log shown in the panel with
  folded quiet passes; custom 1.5 min = 90 s, 5 s → 15 s with a toast. Found and fixed
  there: `step=1` refused fractions silently; the unit menu's text was clipped. Startup
  fix `496dea8` confirmed: B closed, two notes made on A, B started → listed within 3 s.
  **Android 36 emulator** (`duels_alpha`): menu items present ("Keep syncing in the
  background"), 1 min persists across a force-stop, background service on + home screen
  → passes 60 s apart for 3 min (log.json).
