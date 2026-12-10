# 0026: Throttle each visitor behind a local proxy; known devices skip the account's wait

- Date: 2026-12-09
- Status: accepted
- Decided by: user approved plan 0027 (agent proposed)
- Affects: `crates/mara-server/src/limits.rs` (`client_key`, `Gate::admit`, `Guards`),
  `crates/mara-server/src/store.rs` (`UserFile.devices`), `crates/mara-server/src/lib.rs`
  (`login`), `crates/mara-sync/src/client.rs`, `app/src-tauri/src/sync.rs` (`account.json`)

## Context

Login guessing was throttled per address and per account (plan 0021), with two flaws:

- Behind a Cloudflare Tunnel or local reverse proxy every request arrives from loopback, so
  all visitors shared one address bucket (and one 32-connection cap): any 10 wrong
  passwords held up every user's sign-in for up to 15 minutes.
- The per-account wait applied to everyone signing in to that account, including its
  owner's devices (Mara Sync signs in at every start). So it was capped at 60 s, which
  still allowed ~1,400 guesses a day.

## Decision

- From a **loopback** peer only, the throttled address is the visitor's, taken from
  `CF-Connecting-IP`, else the last `X-Forwarded-For` entry, else `X-Real-IP`. Headers
  from any other peer are ignored. Loopback has no per-address connection cap (the
  1024 total still applies).
- A successful login returns a **device secret** (32 random bytes); the server keeps only
  its SHA-256, at most 20 per account, cleared by a new password. A login carrying a
  known secret is throttled per address only, and its success does not reset the
  account's failure count.
- With that, the per-account cap rises from 60 s to 15 minutes (~100 guesses a day).

## Alternatives considered

- *A `--trusted-proxy` flag* (offered 2026-12-07): one more setting to get right; a local
  proxy is the only common case, and only the server machine can connect from loopback.
- *Trusting forwarded headers from any peer*: anyone could pick their own address.
- *Keeping the 60 s cap*: guessing stays ~14 times faster.
- *Session tokens that never expire, instead of device secrets*: a stolen token would then
  be a permanent login; the device secret still needs the password.

## Consequences

- A proxy on another machine still makes its visitors share one address (documented in
  `docs/SELF_HOSTING.md`).
- Only a device that never signed in to an account waits during an attack on it.
- Old clients work (no device secret: they wait like a new device); old servers ignore the
  field.
