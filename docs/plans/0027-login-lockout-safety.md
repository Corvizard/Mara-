# Plan 0027: Login throttling that stops guessing without locking anyone out

- status: done
- owner: claude-opus-5-5 · created: 2026-12-09

Builds: **mara-server** and **mara-sync** (client crate + Mara Sync app). Nothing in `mara`.

## Context

The user asked (2026-12-09) whether logins can be brute-forced, then whether one known
username lets anyone take the service down. What the code shows:

- **Whole server, no username needed (worst).** Behind a Cloudflare Tunnel or local
  reverse proxy, every request reaches mara-server from 127.0.0.1, so
  `ClientIp` (`crates/mara-server/src/lib.rs:178-190`) gives everyone the same key. The
  per-address throttle (`limits.rs` `Guards::login_ip`, 10 free, then up to 15 min) then
  blocks **every user's sign-in** after any 10 wrong tries, under any names.
- **One account, with its username.** `login_user` (5 free, up to 60 s) lets a stranger
  keep that account's sign-ins waiting. Mara Sync keeps its session token only in memory
  (`crates/mara-sync/src/client.rs` `Client::login`, `authed`) and signs in on every app
  start and after a 401 (sessions idle out after 24 h, `store.rs:239`), so the owner's
  **own devices** get "wait" errors. Other accounts are not affected.
- **Brute force itself:** after the ramp, about 1 guess/min per account (~1,400/day from
  many addresses). The 60 s cap was kept low only because of the lockout problem above.
- **Not a CPU problem:** the server checks a login with one SHA-256 (`store.rs:686`
  `login`, `auth_matches`); the slow Argon2id runs on the client. Connection, body and
  memory limits already exist (`limits.rs`).

Goal: guessing gets far slower, and neither strangers nor a known username can block the
server or the owner's existing devices.

## Approach

1. **Real client address behind a tunnel or proxy (fixes the whole-server block).**
   In `ClientIp`, when the TCP peer is loopback, take the client address from
   `CF-Connecting-IP`, else the rightmost `X-Forwarded-For` entry, else `X-Real-IP`; parse
   it as an `IpAddr` and key it with the existing `limits::ip_key`. Any other peer: headers
   ignored (they can't be spoofed from the internet: only a process on the server machine
   connects from loopback). No setting for the user to get right; works with the existing
   Cloudflare/Caddy/nginx setups in `docs/SELF_HOSTING.md`. The admin listener
   (`admin.rs` `PROXY_HEADERS`) is untouched.

2. **Known devices skip the per-account wait (fixes the one-username block).**
   - On a successful `/v1/login` the server returns a `device` secret (32 random bytes,
     hex) next to `token`, and keeps SHA-256 of it in the account's `UserFile`
     (`store.rs:31`) as `devices: Vec<{hash, last_used}>`, at most 20 (oldest dropped).
   - A login carrying a valid `device` for that user is not checked against or counted in
     `login_user`; it still counts per address (`login_ip`), and the password is still
     required. A wrong password with a valid device counts per address only.
   - Password change and recovery (`lib.rs` `change_password`, `set_recovery` paths) clear
     the account's devices; each device gets a new one at its next login.
   - Client: `Client::login` sends the stored `device` and keeps the one returned;
     `app/src-tauri/src/sync.rs` `Account` gets `#[serde(default)] device: Option<String>`,
     saved with `save_account` (already owner-only, 0600).
   - Old clients/servers keep working: the field is optional both ways (serde ignores
     unknown fields; old clients just never skip the wait).

3. **Then raise the per-account limit for unknown devices:** `login_user` max 60 s →
   15 min (`limits.rs` `Guards::default`), about 100 guesses a day per account. Only a
   brand-new device signing in during an attack waits; the reply already says how long
   (`slow_down`). Comment updated to say why the cap can now be high.

## Files

- `crates/mara-server/src/lib.rs`: `ClientIp`, `LoginRequest`/`LoginReply`, `login`,
  password change/recovery clear devices.
- `crates/mara-server/src/limits.rs`: `Guards` gets a check that skips `login_user`; cap.
- `crates/mara-server/src/store.rs`: `UserFile.devices`, `add_device`, `known_device`,
  clear on auth change.
- `crates/mara-sync/src/client.rs`: send/receive `device`.
- `app/src-tauri/src/sync.rs`: persist `device` in `account.json`.
- Docs: `docs/SELF_HOSTING.md` (limits paragraph, proxy note), ADR (next number) for
  device secrets + trusted loopback headers, `docs/STATUS.md`.

## Verification

- `crates/mara-server/tests/hardening.rs` (raw TCP from 127.0.0.1, so headers simulate
  addresses), new tests:
  - 10 wrong logins with `CF-Connecting-IP: 203.0.113.1` don't block a login with
    `CF-Connecting-IP: 203.0.113.2` for another user.
  - A forwarded header from a non-loopback peer is ignored (unit test on the extractor
    logic with a fake peer address).
  - After the account is throttled by wrong guesses, a login with the right password and
    a valid `device` succeeds; without `device` it gets 429.
  - A password change makes the old `device` unknown.
  - Existing `wrong_passwords_are_throttled` / `right_password_works_after_...` still pass.
- `crates/mara-sync` two-device tests (`tests/two_devices.rs`) still pass; one asserts the
  device secret is saved and reused.
- `just check` green. Real app: `just server` + `just run-sync`, sign in, restart, confirm
  `account.json` holds `device` and sync works; an old server (no `device` in reply) still
  signs in.

## Not included (offered)

- Rejecting common passwords at sign-up (client side, since the password never reaches
  the server; ~10k-word list adds ~80 KB to Mara Sync only).
- Admin page notice of repeated failed logins per account.

## Log

- 2026-12-09: approved by the user.
- 2026-12-09: built. Changes from the plan: (a) the per-address **connection** cap (32)
  also shared one bucket behind a tunnel; loopback is now exempt from it (total 1024
  still applies). (b) Only a password change (`Store::change_password`, which also covers
  recovery) and the admin's reset (`set_user`, a fresh file) clear devices; storing a new
  recovery code doesn't. (c) A known device's success doesn't reset the account's failure
  count (it would give guessers fresh free tries). ADR 0026. Tests: `limits.rs` unit tests
  (`client_key`, loopback gate), `tests/hardening.rs` (tunnel visitors, known device under
  attack, new password forgets devices), `tests/two_devices.rs` (client keeps its secret).
  Not run in the real app: the client part is the Rust crate the tests drive.
