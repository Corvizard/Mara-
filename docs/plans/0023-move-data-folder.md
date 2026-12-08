# Plan: Move the server's data folder from the admin page

- status: done (approved 2026-12-07)
- owner: claude-opus-5-5 · created: 2026-12-07

## Goal

The server's owner moves where notes are kept from the admin page, without editing the
launcher, Task Scheduler or systemd, and without losing anything if the move fails.

## Context and constraints

- Build: `mara-server` only.
- Everything lives in one folder (`--data`, `main.rs` line ~113: the single place every
  command resolves it). The open `Store`, caches, certificates, config and admin
  sessions all hold paths into it, so moving it under a running server means rebuilding
  all of that, which is effectively a restart. The admin page already has "applied at
  the next start" settings (Ports).
- The launcher (`%LOCALAPPDATA%\mara-server`), Task Scheduler and systemd units keep
  passing the **old** path; a move must keep them working unedited.

## Approach

1. **Admin page → "Data folder"**: shows the current folder (absolute) and its size, a
   "Move to" path field and **Move at next start**. The running server checks the target
   at once: an absolute path, not inside the current folder (and not containing it),
   empty or missing, creatable and writable by the server's user (writes and deletes a
   test file). It saves `move_to` in `config.json` and the page says "Moves to … at the
   next start; restart the server" with **Cancel**. Same pattern as Ports.
2. **At start-up** (before anything opens the folder), if `move_to` is set:
   copy everything to the new folder, check that every file arrived with the same size,
   then delete the old contents and leave one file there, `moved-to.txt`, holding the new
   path. On any failure the copy is deleted, the old folder stays in use, and the error
   goes to the console and to the page (`move_error`). Copy-then-delete (not rename):
   it works across disks and never leaves data half in two places. Needs free space for
   one copy during the move.
3. **Following the pointer**: whenever the folder given (or defaulted) contains
   `moved-to.txt`, the server and every command use the folder named there (one hop
   only; a pointer to a pointer is an error). The console's first line already prints the
   folder in use. So the launcher, services and `--data OLD` keep working.

## Steps

- [x] 1. `config.rs` (`move_to`, `move_error`), `main.rs` (resolve pointer, perform the
  pending move), new `src/datadir.rs` (check target, copy-verify-delete, pointer); unit
  tests: move succeeds, failure leaves the old folder intact, pointer followed, one hop.
- [x] 2. `admin.rs` (`GET` shows folder, size and pending move; `POST
  /api/data-folder {path|null}`), `admin/admin.js` section; tests in `tests/admin.rs`
  (bad targets refused, pending move saved and cancelled).
- [x] 3. `SELF_HOSTING.md` (moving the data folder, page first), STATUS; headless
  Chromium check of the page; a real move on a scratch server by restart.

## Verification

`cargo test -p mara-server`; a scratch server: move from the page, restart, check that
devices still log in and notes and images are there, the old folder holds only the
pointer, and `--data OLD` commands (`accounts`) see the moved data.

## Risks and open questions

- Big folders take time to copy at start; the console shows progress per 1 000 files.
- A target on a disk that is missing at a later start (unplugged drive): the pointer
  leads nowhere and the server stops with a clear message instead of starting empty.
- Windows: paths with spaces and drive letters; `%LOCALAPPDATA%` stays the launcher's
  pointer location.

## Log

- 2026-12-07: drafted after the user asked to change the data folder from the admin page.
- 2026-12-07: approved and built. `src/datadir.rs` (resolve pointer, check target, copy →
  verify sizes → pointer → delete old; failure clears the copy), `main.rs` (`move_if_asked`
  on `serve`, before the store opens; all commands follow the pointer), admin "Data
  folder" section + `POST /api/data-folder`. Tests: 4 unit, 1 admin. Real run on a
  scratch server: move asked on the page (headless Chromium), restart with the old
  `--data`: data moved (note checksum equal, 0700 folder, 0600 admin.json kept), old
  folder holds only `moved-to.txt`, `accounts --data OLD` lists the account, served salt
  equals the moved account file. Not done: progress lines (only every 1 000 files) were
  not seen on this small folder; no Windows run.
