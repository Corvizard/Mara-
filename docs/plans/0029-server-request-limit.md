# Plan: Per-account request limit on the sync endpoints

- status: draft (waiting for the user's approval)
- owner: Claude Code / claude-opus-5-5 · created: 2026-12-14
- build: **mara-server** (the limit) and **mara-sync** (the client waits when told to).
  `mara` unchanged.

## Goal

A signed-in account can't hammer the server. Today the sync endpoints have no request-rate
limit: a script with any account (anyone, with open sign-up) can call list/pull/push as fast
as the connection allows. The limit must not slow a normal first sync of a large library.

Asked by the user on 2026-12-14, against automated flooding. The 15 s limit on "Sync now"
(`56de869`) only governs the official app; a script ignores it.

## Context and constraints

- Present limits (`crates/mara-server/src/limits.rs`): login/recovery throttles per address
  and per account, sign-up quotas, connections (32 per address, 1024 in all, idle 60 s,
  lifetime 15 min), memory for bodies (512 MiB in all, 160 MiB per account), storage
  quotas. Behind the owner's Cloudflare tunnel, the visitor's address comes from
  `client_key` (ADR 0026).
- Private routes go through the `session` middleware (`crates/mara-server/src/lib.rs`
  `session`, about line 93): the account is known there, before any body is read (KB
  `rust-axum-servers.md:30-53`). The new check belongs right after `user(...)`.
- Volumetric floods (many machines, no account) are Cloudflare's job, not the app's.
- Old clients (v0.3.12 and earlier) must keep working: on 429 they show "too many
  attempts; wait a minute" and retry on their next interval. Acceptable; no breakage.
- Minimal: no new dependency (a token bucket is ~40 lines next to `Quota`).

## Prior art

- KB: `rust-axum-servers.md:30-53` (check auth before reading bodies; axum has no
  timeouts), and "Login throttles behind a tunnel" in the same topic (per-visitor keys via
  `client_key`).
- In repo: `limits.rs` `Quota` (fixed window, bounded map, `MAX_ENTRIES`) is the pattern to
  follow for memory bounds.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Limits | `crates/mara-server/src/limits.rs` `Quota`, `Guards`, `MAX_ENTRIES` | add `Bucket` + a `requests` guard |
| Middleware | `crates/mara-server/src/lib.rs` `app` (routes), `session` | check the bucket per account |
| Tests | `crates/mara-server/tests/hardening.rs` | burst, 429, Retry-After, recovery |
| Client | `crates/mara-sync/src/client.rs` `http_err`, `Error` | a distinct "busy, retry in N s" |
| Engine/app | `crates/mara-sync/src/engine.rs` `sync_once`; `app/src-tauri/src/sync.rs` `run` (the "not before" wait) | stop the pass, wait, resume |
| Docs | `docs/SELF_HOSTING.md` "Limits and safety"; new ADR 0028 | tell owners what the limit is |

## Approach

**Server.** A token bucket per account: **burst B, refill R per second**. Every request on a
private route takes one token. With none left the server answers **429 with
`Retry-After: <seconds>`** and a body saying it's a rate limit. It's checked in `session`
right after the account is known, so a refused request costs no body read and no disk
access. The map is bounded like `Quota` (`MAX_ENTRIES`, stale entries pruned). Per account,
not per address: one account can't escape by changing address, and one household's devices
share a budget only through their account.

**Numbers come from a measurement (step 1), not a guess.** The test harness counts the
requests a first sync makes for 500 notes with images, and a steady-state pass. Starting
point to check against that: **B = 1000, R = 10/s** (a first sync of hundreds of notes fits
in the burst; a 15 s timer uses a few requests per pass; a script is held to 10/s, about
36,000 an hour instead of unlimited).

**Client.** `client.rs` maps a 429 that carries `Retry-After` on a private route to a new
`Error::Busy(Duration)`; logins keep their current message. `sync_once` returns it as is.
Everything the pass already did is kept (state is saved per note). `sync.rs` `run` then
sets the "not before" time to `Retry-After` (at least 15 s) and shows "The server is busy:
syncing again in N s" instead of an error. The sync log (ADR 0027) records it.

**Owner control.** Constants first. An admin-page knob only if the user wants one (open
question below).

## Steps

- [ ] 1. Measure: a test in `crates/mara-sync/tests/` counts server requests for a first
  sync of 500 notes (some with images) and for a quiet pass. Record the numbers in this
  plan's Log; fix B and R from them.
- [ ] 2. `limits.rs`: `Bucket` (per key, bounded map) + unit tests: burst, refill, wait time
  correct, memory bounded. `Guards.requests`.
- [ ] 3. `lib.rs` `session`: take a token per request; 429 + `Retry-After`. Integration test in
  `tests/hardening.rs`: B requests pass, the next is 429 with a sane Retry-After, after
  waiting it passes again, another account is unaffected.
- [ ] 4. Client: `Error::Busy`, engine stops the pass, `sync.rs` waits and says so. Engine
  test with a server that returns 429 mid-pass: the next pass finishes the sync, nothing
  lost or sent twice.
- [ ] 5. Docs: ADR 0028 (per-account bucket, numbers and why, old clients), SELF_HOSTING
  "Limits and safety", ARCHITECTURE invariant. `just check`.
- [ ] 6. Real check: scratch server + two desktop instances; a scripted loop with one
  account's token hits 429 at B requests; the app on another account syncs on; the app
  itself, told to wait, shows the message and resumes.

## Verification

- `just check` (new unit, integration and engine tests).
- Step 1 numbers show a large first sync stays inside the burst.
- Step 6 run in the real app, both builds: mara-server and Mara Sync.

## Risks and open questions

- **Numbers:** B and R from step 1; to confirm with the user.
- **Admin knob:** constants only (proposed), or a "requests per second" field under
  Limits on the admin page?
- **Unauthenticated private-route floods** (bad tokens): currently a cheap token lookup each.
  Proposed: leave it to connection caps + Cloudflare unless a measurement shows the lookup
  costs; say so in the ADR.
- An account that really syncs a very large library (thousands of notes) would wait between
  bursts on its first sync: slower, never broken (the pass resumes).

## Log

- 2026-12-14: drafted at the user's request; to be approved before any code.
