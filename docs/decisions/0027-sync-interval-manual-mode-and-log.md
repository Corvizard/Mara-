# 0027: Sync interval, manual-only mode and the sync log

- Date: 2026-12-14
- Status: accepted
- Decided by: user (setting in the "⋯" menu, custom value, manual = nothing leaves until
  asked, log hidden by default) with Claude Code / claude-opus-5-5 (details below)
- Affects: `app/src-tauri/src/sync.rs` (`auto_interval`, `sync_now`, `nudge`, `run`),
  `nearby.rs` (`run`, `record`), `sync_log.rs`, `app/src/sync/settings.ts`; mara-sync only

## Context

Both sync loops ran every 15 s with no way to change it (battery, mobile data, server load).
A user report (2026-12-14: new notes hidden until a restart) also showed there was no record
of what a pass did, so a problem could not be traced after the fact.

## Decision

- One per-device interval for server and nearby sync: 15 s default, presets 1/5/15 min,
  custom 15 s–24 h, or 0 = **manual only**. Stored in `sync/settings.json` in Rust, because
  the tray and the Android background service sync without a window.
- **Manual only** means nothing syncs until "Sync now": no timer, no push 2 s after an
  edit, no pass on window focus or at start-up, no pass when a nearby device turns up.
  "Sync now" then syncs with the server and nearby devices. Devices that call this one
  are still answered: refusing them would make their syncs look broken.
- Nearby pairs sync at the faster of the two devices' settings, since either may call;
  "lately" in the who-calls rule is `2 × interval`.
- A waiting sign-up is looked at on the default 15 s timer whatever the setting: it is
  not a sync.
- "Sync now" and window focus start a server pass at most once per 15 s (user,
  2026-12-14; `sync.rs` `MANUAL_GAP`). A request sooner is queued for the rest of the 15 s,
  not dropped, so repeated presses become one pass; the button says how long. This only
  spares the server what the app itself sends: a script ignores it, so abuse must be
  limited on the server.
- **Sync log:** every pass (server, or a nearby device by name) goes into `sync/log.json`
  (last 50, newest first), recorded always, shown in the Sync panel only when "Show sync
  log" is on (off by default, per device). Passes that move nothing, or fail with the same
  error again, fold into the newest entry from the same source with a count. Counts,
  times, errors and device names only: no note titles, contents or IDs.
- The settings live in the header's "⋯" menu (the app's settings for now), inserted by
  `app/src/sync/settings.ts` so the `mara` bundle has none of them.

## Alternatives considered

- Intervals below 15 s: only cost battery and server load; edits already go out 2 s after
  typing stops.
- Separate intervals for server and nearby: two knobs for one idea.
- Log only while shown: loses the history the log is for (a restart erased the evidence in
  the 2026-12-14 report).
- One log line per pass: a 15 s timer fills 50 lines in about 12 minutes.

## Consequences

- Any new sync trigger must respect `auto_interval()` (`None` = manual): check it before
  waking a loop on anything but a user action.
- The log must stay free of note contents and IDs; it is plaintext on the device.
