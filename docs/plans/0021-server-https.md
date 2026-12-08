# Plan: An internet-ready mara-server: HTTPS, sign-up, admin page

- status: in-progress (approved 2026-12-06 with `lettre`; steps 1–2 built)
- owner: claude-opus-5-5 · created: 2026-12-06

## Goal

A general user can run their own `mara-server`, reach it from the internet over HTTPS, and
let people (themselves, family) sign up from Mara Sync. Devices need only the **address,
username and password** (user, 2026-12-06): no fingerprints, no extra software. Setting the
server up and managing accounts happens in a small **admin page** served by the server.

User decisions (2026-12-06): port forwarding is the default way to expose the server
(Tailscale, Cloudflare Tunnel etc. documented, not built in); HTTPS must be seamless;
UPnP first, typed address as the fallback, no third-party "what is my IP"; domains and bare
IP addresses both supported; sign-up modes open / request (admin approves) / invite-only,
**default request**; the app shows the recovery code right after an encrypted sign-up;
admin UI both as a web page and reachable from Mara Sync on the same PC; **email
verification** as a server-side toggle for open servers.

## Context and constraints

- Devices trust only certificates from a public authority (address + credentials only), so
  certificates come from **Let's Encrypt**: domain (90 days) or bare IP (`shortlived`, about
  6 days, GA 2026-01-15). Validation reaches external port **443** (TLS-ALPN-01).
- **Routers refuse UPnP forwarding of ports below 1024** (this PC's router: 80/443 "not
  authorized", 1024+ allowed; miniupnpd's default). So the page tries UPnP, and when the
  router refuses it shows exactly what to forward by hand and checks it worked. KB
  `home-server-reachability.md`.
- Let's Encrypt has rate limits: the page checks with the **staging** server first, and
  only a passing check is followed by a real certificate.
- The admin page listens on **localhost only** by default. Localhost is no protection by
  itself (KB `local-web-app-security.md:12-36`): admin password, session cookie, and an
  Origin/Host check on every request.
- Accounts: the app never sends the password; it sends a login key derived from it (as for
  login). The server can't read encrypted accounts and can't reset their passwords
  (recovery code only), as today (ADR 0011, 0013).
- mara-server only for the server parts; the app parts are mara-sync only (`app/src/sync`).
  Plain HTML/CSS/JS embedded in the binary for the admin page, no framework, no new
  dependency expected beyond the approved `instant-acme` and `igd-next`.

## Prior art

- KB `home-server-reachability.md` (UPnP low ports), `local-web-app-security.md:12-36`
  (local admin pages), `lan-https-certificates.md:12-26` (clients reject self-signed).
- `instant-acme` 0.8.6 and `igd-next` 0.18 approved and in use (steps 1–2).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| TLS, certificates | `crates/mara-server/src/tls.rs` | built in step 1 |
| Router | `crates/mara-server/src/upnp.rs` | built in step 2 |
| Accounts | `crates/mara-server/src/store.rs` (`set_user`, `UserFile`, `salt`, `login`) | sign-up, approval |
| API, serving | `crates/mara-server/src/lib.rs` (`app`, `serve_*`), `main.rs` | new routes, listeners |
| App | `app/src-tauri/src/sync.rs` (`sync_connect`), `app/src/sync/panel.ts` (`showConnect`) | sign-up form |
| Client | `crates/mara-sync/src/client.rs` | sign-up call |
| Docs | `docs/SELF_HOSTING.md`, `docs/SYNC-TEST.md` | user steps |

## Approach

- **Server settings** in `<data>/config.json`: public address (domain or IP), sign-up mode
  (`open` | `request` | `invite`, default `request`), whether HTTPS is on. The CLI flags
  (`--https`, `--listen`) still work and override.
- **Listeners**: the public one (default `0.0.0.0:8443`; TLS once a certificate exists,
  plain HTTP for home use when no address is set) and the admin one (`127.0.0.1:8788`).
- **Sign-up** (`POST /v1/signup {user, salt, auth, invite?}`): open → account active;
  request → account `pending` until the admin approves (login answers "waiting for
  approval"); invite → needs a valid single-use invite code. Usernames as today.
- **Email verification** (toggle, offered for `open` sign-up): sign-up then needs an email
  address; the server mails a 6-digit code (15 minutes, 5 tries) that the user types in
  Mara Sync; the account is active once verified. Mail goes out through an SMTP account
  the admin enters on the page (presets for common providers, "Send test email"); a home
  server can't send mail directly (port 25 blocked, spam filters). Email addresses are
  stored only when the toggle is on and shown only on the admin page. The SMTP password
  lives in `config.json` (owner-only). Library: `lettre` 0.11 (MIT; `smtp-transport`,
  `builder`, `tokio1-rustls`, `ring`, `webpki-roots`; no native-tls/aws-lc): **needs approval**.
- **Admin page** (`/` on the admin listener):
  - First start: the console prints a one-time setup link (token) to set the admin password.
  - *Status*: address, listener, certificate (issuer, expiry, next renewal, last error).
  - *Internet access*: enter domain or IP (pre-filled from UPnP when the router answers);
    "Set up port forwarding" (UPnP), or the exact by-hand steps; **Check** (Let's Encrypt
    staging validation, i.e. a real outside connection) → **Get certificate** (production).
  - *Accounts*: pending requests (approve / deny), accounts (remove; reset password for
    unencrypted ones), sign-up mode, invite codes (create / revoke), email verification
    on/off and the mail account (with a test email).
- **Mara Sync**: the connect form gets "Create account" (with an invite field when the
  server asks for one); after an encrypted sign-up the recovery code is shown at once;
  "Waiting for approval" state. On the desktop, Sync → **Manage server** opens the admin
  page when a server answers on this PC's admin port.

## Security (user, 2026-12-06: production-ready, assume an open server on the internet)

Threat model: anonymous attackers on the internet (scanners, bots, DoS), hostile account
holders on an open server, a malicious website in the admin's browser, and a stolen copy of
the data folder. Not in scope: a compromised server machine (it only ever sees ciphertext of
encrypted accounts; ADR 0011).

Audit of the existing server (2026-12-06), fixed in step 3a:

1. Every route accepts 80 MB bodies, read before any login check: unauthenticated memory
   exhaustion. → small limits on public routes; large bodies only after the token is checked
   (middleware before the body is read).
2. Session tokens never expire and accumulate in memory. → idle expiry and a cap per
   account (oldest evicted).
3. No storage limits: one account can fill the disk. → per-account quota (configurable)
   and a free-disk floor below which writes are refused.
4. The record-index cache only grows. → bounded (least recently used out), and a record
   count limit per note.
5. No rate limits on login, sign-up, recovery or the admin page. → per-IP and per-account
   limits with growing delays, bounded memory.
6. No connection limits or timeouts (`axum::serve` sets none: slowloris). → global and
   per-IP connection caps, TLS handshake timeout (exists), idle timeout and maximum
   connection lifetime on the IO.

7. Storage is never reclaimed (user, 2026-12-06: secure this and similar cases): images are
   never deleted (`SELF_HOSTING.md` "Limits"); a deleted note keeps all its records (only a
   `deleted` marker is added); and `DELETE` of a note the server never had creates a
   directory, so an account can exhaust inodes with random IDs regardless of byte quotas.
   → step 3c: quotas count bytes **and** notes/images; deleting an unknown note changes
   nothing; images unused for 30 days are collected (devices report which images their
   notes use; on encrypted accounts only they can tell); a deleted note's records are
   purged 30 days after deletion, leaving a small tombstone.

Checked and fine: Argon2id 64 MiB × 3 on the client (guessing costs the attacker each time;
the server stores `SHA-256(auth)` only); constant-time comparison; fake salts for unknown
users; usernames and note IDs validated (no path traversal); atomic account writes.

Rules for the new code (steps 3–6): every input bounded and validated; every secret
compared in constant time and stored hashed (invites, email codes, admin password,
sessions); every per-attacker table bounded; admin page with CSP (`default-src 'self'`,
no inline script), `frame-ancestors 'none'`, Host and Origin checks, SameSite=Strict
HttpOnly cookies; nothing secret in logs; errors that don't reveal whether an account
exists beyond what sign-up unavoidably shows. Each step ends with an audit pass against
this list, recorded in the Log.

## Steps

- [x] 1. ACME + TLS serving (`tls.rs`), `serve --https` (done, see Log).
- [x] 2. UPnP (`upnp.rs`) (done; low-port refusal found, see Log).
- [x] 3a. Hardening of the existing server (Security 1–6), with tests.
- [x] 3c. Storage lifecycle (Security 7): counts in quotas, unknown-note deletes, image
  collection (server endpoint + mara-sync engine report), purge of deleted notes; tests.
- [x] 3. Settings + accounts: `config.json`, account states (pending), invites,
  `/v1/signup`, login answers for pending accounts; tests in `crates/mara-server/tests/`.
- [x] 3b. Email verification: SMTP settings, codes (expiry, tries, single use), sign-up
  with email when on; tests with a fake mail sender (no network).
- [x] 4. Admin listener + page: setup token, admin password (derived hash, like accounts),
  session, Origin/Host checks; status, accounts, sign-up mode, invites. Tests for auth and
  the checks.
- [x] 5. Internet access on the page: address, UPnP or by-hand steps, staging check, real
  certificate, certificate status; runtime switch from plain HTTP to HTTPS without restart.
- [x] 6. Mara Sync: sign-up form, invite field, email + code entry, pending state, recovery code after sign-up.
  Real webview + emulator check. ("Manage server" link dropped; emailed-code screen built
  but unchecked: email work paused, see Log 2026-12-07.)
- [x] 7. Docs: `SELF_HOSTING.md` rewritten around the admin page (plus "Other ways to reach
  your server"), `SYNC-TEST.md` internet part, ADR 0023, ARCHITECTURE, STATUS; `just check`.
- [x] 8. Real test with the user: port 443 forwarded by hand on this router, certificate for
  the public address, phone on mobile data signs up (request mode), admin approves, sync.

Later (own plan): run the server from inside Mara Sync (host without a separate program,
Windows/macOS).

## Verification

- `cargo test -p mara-server`: sign-up in each mode, pending login refused, invites single
  use, admin auth and Origin checks, certificate swap (exists).
- Admin page driven in a browser (Playwright against the real server binary).
- Step 8 on real devices over the internet.

## Risks and open questions

- CGNAT or a second router: no forwarding works; the page says so plainly (UPnP address
  check) and points to the documented alternatives.
- A server reachable from the internet with sign-up `open` invites abuse; default is
  `request`, and the page warns when choosing `open`.
- The page's staging check needs port 443 reachable at that moment: the server must answer
  on the forwarded port while checking (it does: same listener).
- No login rate limiting yet (known limit, ADR 0013): becomes more important on the
  internet; propose adding a simple per-IP limit in step 3.

## Log

- 2026-12-06: drafted after the user chose port forwarding as the default and asked for
  seamless HTTPS.
- 2026-12-06: user: UPnP is the default for the address (and port), typing it the fallback;
  no third-party lookup. Domains supported alongside IP addresses.
- 2026-12-06: approved with `instant-acme` and `igd-next` (`rcgen`, `tokio-rustls`,
  `rustls` come with instant-acme at the same versions: nothing new in the tree). Step 1
  done: `crates/mara-server/src/tls.rs` (ACME TLS-ALPN-01 on the serving listener,
  `shortlived` for IPs, storage in `<data>/tls/`, renewal at a third of the life left with
  backoff, live swap), `serve --https [ADDRESS] [--staging]`; tests: 3 unit (validity
  dates, renewal time, stored-cert reuse) + `tests/https.rs` (live swap, validation ALPN,
  API over TLS). Step 2 code: `upnp.rs` (public address, forwarding with lease renewal and
  removal on stop/SIGTERM, CGNAT check).
- 2026-12-06: **finding, blocks the UPnP default**: this PC's router answers UPnP (public
  address) but refuses to forward external 80 and 443 ("not authorized"); 1024, 8443,
  44300 are allowed. miniupnpd's default rules allow only 1024+, so most routers will do
  the same; Let's Encrypt validates only on 80/443. KB: `home-server-reachability.md`.
  Asked the user how to proceed (pinned server key on a high port vs. forwarding 443 by
  hand).
- 2026-12-06: plan revised after the user's direction (address + credentials only; sign-up
  modes; admin page, also from Mara Sync). Awaiting approval.
- 2026-12-06: user added email verification as a toggle for open servers (step 3b).
- 2026-12-06: approved with `lettre` (measured: +7 crates, +289 KB release binary). User asked
  for heavy security auditing (open server on the internet): Security section and step 3a.
- 2026-12-06: user: images never being deleted, and similar cases, must be secured against
  abuse: Security 7, step 3c (found also: deleted notes keep records; DELETE of unknown notes
  creates directories).
- 2026-12-06: step 3a, part 1 (Security 1, 2, 5, 6) in `src/limits.rs`, `lib.rs`, `store.rs`:
  routes split into public (16 KiB bodies) and private (session checked in middleware before
  the body is read; Content-Length required; memory budget 512 MiB total, 160 MiB per
  account, blob replies counted too); sessions end after 24 h idle / 30 days, at most 20 per
  account and 100 000 in all; wrong password/recovery throttled per address (IPv6 per /64;
  10 free, then 1 s doubling to 15 min) and per account (5 free, 2 s doubling to 1 min: low
  cap so the owner can't be locked out for long); connections capped 1024 total / 32 per
  address, closed after 60 s idle or 15 min. Tests: `tests/hardening.rs`, `limits.rs` units.
  Audit notes: behind a reverse proxy or tunnel all clients share one address (127.0.0.1),
  so per-address limits become global; step 7 docs must say so (trusting X-Forwarded-For
  only when configured is a later option). Remaining: Security 3, 4 (quotas, cache bound).
- 2026-12-06: step 3a, part 2 (Security 3, 4): per-account quota (2 GiB / 10 000 notes /
  20 000 images; optional server-wide byte limit; `Store::set_quota`, set from config.json
  in step 3), checked before writing, usage counted from disk once then tracked; 20 000
  records per note; index cache bounded at 2 M records (LRU); deleting an unknown note
  creates nothing (half of Security 7); limits answer 507, storage errors 500 without paths;
  client shows plain messages for 429/503/507. Audit notes: blob uploads aren't serialized,
  so concurrent uploads can overshoot the quota by what's in flight (bounded by the 160 MiB
  per-account memory budget); the global note-index lock is held during file writes, so
  big pushes of different accounts run one at a time (pre-existing; fine at home scale,
  revisit if a server has many active users). Free-disk floor not done: std has no
  free-space call and a crate is a new dependency; the server-wide limit covers it.
- 2026-12-06: step 3c (Security 7). Deleting a note frees its records at once (marker kept;
  50 000 markers per account, oldest dropped); notes deleted by older servers are freed when
  listed. Engine rule: when the server holds fewer records than a device pulled, the device
  resets that note and sends all of it (covers freed notes and restored backups); the
  strengthened `edit_beats_delete` test fails without the rule (checked). Images: devices
  report the images in use after a complete pass, daily (`POST /v1/blobs-in-use`, 4 MiB
  limit); reported ones get their mtime renewed, ones not renewed for 30 days are deleted,
  and the reply names used images the server lacks, which the device uploads again
  (self-healing). Uploads set the mtime, so new images are safe for 30 days. Audit notes:
  the server learns which image IDs are still in use (it already knew all IDs; on
  encrypted accounts they stay opaque); a client that reports an incomplete list only
  harms its own account; **older clients + this server** lose earlier content in the
  edit-after-delete case, so devices must be updated with the server (SELF_HOSTING.md).
- 2026-12-06: full security review of sync + server code (user's request), by reading the
  code; not exploited in practice. Findings, most severe first (none fixed yet):
  R1 HIGH nearby pairing (`peer/nearby.rs` `join`/`host_pairing`): the joiner sends
  HMAC(code, keys) first, so an active attacker on the network posing as the host (fake
  mDNS "pairing" entry, or ARP spoofing) brute-forces the 20-bit code offline in
  milliseconds, then pairs with the real host within its 2 minutes and receives every note
  (and can join the victim to its own group). Fix: a PAKE (SPAKE2/CPace; new dependency)
  or a short-authentication-string comparison. R2 MEDIUM nearby DoS (`app/src-tauri/src/
  nearby.rs` `incoming`, `peer.rs` `MAX_MSG`): every connection gets a thread and takes the
  global notes lock *before* TLS/auth, so anyone on the network can stall all syncing
  (nearby and server); messages up to 128 MiB are allocated before the peer is known
  (memory exhaustion on phones). R3 MEDIUM app accepts `http://` to public servers
  (`sync.rs` `check_url`): the login key (a lasting credential) and plain accounts' notes
  travel in the clear. R4 MEDIUM server `index_log`/`snapshot` read a note's whole log into
  memory (up to the 2 GiB quota) per cache miss, outside the memory budget. R5 LOW-MEDIUM
  concurrent uploads of one image share `<hash>.tmp`: the stored image can be corrupted and
  is never repaired (devices fail on that note for good). R6 LOW mDNS sightings replace a
  member's addresses and are unbounded (address poisoning, memory). R7 LOW `account.json`
  (login key + master key) is world-readable between write and chmod; the server's data
  folder uses the default umask (users/*.json, secret readable by other local users).
  R8 LOW codec nonce = HMAC(aad · plaintext) without length separation; safe today only
  because IDs have fixed lengths. R9 INFO (inherent): the server operator can guess weak
  passwords of encrypted accounts offline (Argon2id slows it; minimum is 8 characters);
  plain accounts trust the server fully; the server can withhold or roll back records.
  Checked and fine: AEAD use and AAD binding, purpose-separated subkeys, image hash check
  on download, raw-key TLS with membership check, constant-time compares, fake salts,
  ID/path validation, no HTML injection in the sync UI (`textContent` only).
- 2026-12-06: user on R1: pairing is LAN-only and brief, so a PAKE isn't needed; I explained
  the window doesn't limit an offline guess but agreed the exposure is narrow; accepted,
  ADR 0022 made precise, docs say "pair on a trusted network". Fixed: R2 + R6 (03938c3);
  R3 (app refuses http:// except loopback, private, `.local`/`.lan`/`.home.arpa`,
  Tailscale 100.64/10 and `.ts.net`; names must resolve only to such addresses), R4
  (`index_log` and `snapshot` stream: one record in memory), R5 (unique temp names; plain
  accounts' images must match their SHA-256; crash leftovers removed by the image
  collection), R7 (`account.json` created 0600; server data folder 0700), R8 (nonce HMAC
  starts with the AAD length; opening unchanged, old records open). R9 stays as documented.
- 2026-12-06: step 3. `src/config.rs` (config.json: sign-up mode, max_accounts 100,
  max_pending 20, quotas, total limit, address; invites.json: 12-character codes, SHA-256
  stored, 7 days, single use; both re-read when changed on disk), account `pending` +
  `created` in the user file, `GET/POST /v1/signup`, login 403 for pending (only after the
  right key), sessions end when the account file is gone, CLI commands (accounts, approve,
  remove-user, signup, invite, invites, revoke-invite), client `signup_mode`/`sign_up`.
  Limits: 3 sign-ups per address per hour, 30 in all. Tests: `tests/signup.rs` (6),
  `config.rs` units. Audit: inputs bounded (public 16 KiB, usernames validated); invites
  hashed, constant-time compare, not used up by a sign-up that fails for a taken name;
  sign-up necessarily reveals taken names; pending spam bounded (20) and removable.
  Known: removing an account during one of its uploads can leave an empty folder; an
  upgraded server starts in "request" mode (pending accounts can't store anything).
  Per-login rate limit (planned "propose in step 3") was done in 3a.
- 2026-12-06: step 3b. `lettre` 0.11.25 added (as measured). `src/email.rs` (`Mailer` trait,
  `Smtp` always TLS: 465 implicit, otherwise STARTTLS required; `Outbox` for tests;
  presets), config `email_verification` + `smtp`, user file `email` + `verify` (code hash =
  SHA-256(server secret · user · code); 15 min, 5 tries, 5 sends, 1/min), `POST
  /v1/signup/verify` and `/v1/signup/code` (both need the login key: strangers can't burn
  tries or spam the inbox), login 412 for unverified (403 pending), failed mail undoes the
  sign-up, unverified accounts dropped after a day, one account per address. CLI: mail,
  test-email, verify-email. Tests: 4 more in `tests/signup.rs`, address unit test.
  Audit: an open server with verification still mails whoever signs up (bounded by the
  sign-up limits: 3/address/hour, 30/hour); addresses are personal data, shown only to the
  admin (CLI now, admin page in step 4).
- 2026-12-06: step 4. `src/admin.rs` + `admin/{index.html,admin.js,admin.css}` (embedded
  with `include_str!`), on `--admin` (default 127.0.0.1:8788; non-loopback refused, busy
  port only warns). Defences: Host must be this listener's loopback name (421 otherwise:
  DNS rebinding); every non-GET needs `Origin` = the page and `X-Mara-Admin` (403);
  setup link with a 24-byte token, printed once, constant-time compare; admin password
  Argon2id + SHA-256 in `admin.json` (0600), min 10 chars; sessions HttpOnly
  SameSite=Strict, 30 min idle / 12 h max, 32 kept, all dropped on password change;
  one global throttle for login/setup/password change (5 free, then 2 s doubling to 15
  min); CSP `default-src 'none'`, no inline script or style, frame-ancestors none,
  no-store; the script only uses `textContent`; the mail password is never sent back
  (empty field keeps it); mail host restricted to name characters. `keys::MIN_PASSWORD`
  now the one copy (client re-exports). Tests: `tests/admin.rs` (5: host, origin, setup,
  sessions, management without leaks). Checked in headless Chromium: setup, invite,
  log out/in, no CSP violations.
  Then: requests with proxy headers refused (403), so a local tunnel that rewrites Host
  can't expose the page (KB local-web-app-security.md, da2fe1f).
  Accepted: a local process on the server can reach the page (it can read the data folder
  anyway); the global throttle lets a local process delay the admin's login.
- 2026-12-06: step 5. `src/internet.rs`: `Internet` state (off / working{step} / on{url,
  router} / failed{error}); `start(address?)` binds `--https-listen` (default
  0.0.0.0:8443), asks the router (`ask_router`, now shared with `serve --https`), serves
  TLS with the same `Router` value as the plain listener (one set of abuse limits), proves
  reachability with a staging certificate, then gets the real one (`Https::sharing` puts
  both into one `Certs`), saves `config.address`, keeps renewing. A `watch` channel stops
  setup, listener and forwarding (a `Notify` lost early stops); `shut_down` on Ctrl+C
  removes the forwarding but keeps the address, and the next start resumes. Admin:
  `GET /api/internet`, `POST /api/internet/start|stop`; addresses must be a public IP or
  a domain (`check_address`). Page section polls while working. Tests: 2 more in
  `tests/admin.rs` (failure path via a busy port, no network), address unit test; page
  checked in headless Chromium (off and failed states). Not tested: the real UPnP and
  Let's Encrypt path (needs the user's router; step 8). SELF_HOSTING section 4 written
  (it was referenced by server messages but missing).
- 2026-12-07: user asked how to use an existing Cloudflare Tunnel or web server on 443. Works
  with no server change: point it at the plain port. Page: third option under Internet
  access with Cloudflare / Caddy / nginx snippets using the real port (`plain_port` in
  `/api/internet`); fixed a stray "null" (Element.append prints null). SELF_HOSTING:
  section "Already have a Cloudflare Tunnel or a website on port 443?". Open: a
  `--trusted-proxy` option so per-address limits work behind them (offered, not approved).
- 2026-12-07: Windows server build (user tests on Windows). `mara-server` clippy-clean for
  x86_64-pc-windows-gnu; release job `server-windows` (windows-latest, zip). Unix-only: data
  folder chmod (Windows relies on the profile folder's ACL; documented). Untested on a real
  Windows machine until the user's test. Guide: Windows steps (PowerShell, firewall, ports,
  Task Scheduler); existing tunnel / web server: "its own name", "enter nothing on the page".
- 2026-12-07: double-click start (user). `Start Mara server.cmd` in the Windows zip (a .ps1
  opens in Notepad and is blocked by the execution policy), `serve --open` opens the admin
  page (setup link on first start), "Create an account" form on the page, the page shows
  the home address for devices (UDP connect picks the interface, nothing sent), fresh
  accounts shown as "new". Launcher checked under Wine (server up, data in
  AppData\Local); page checked in headless Chromium. Quick start rewritten browser-first.
- 2026-12-07: user-designed account codes (ADR 0023) replace the page's password form:
  host names the account → code; Mara Sync "I have an account code" → owner sets the
  password. Checked in the real Mara Sync webview against a scratch server (account
  created encrypted, synced, code used up) and the page in headless Chromium. Still open
  from the user's list: console prints real URLs, first-run port prompt + ports on the page.
- 2026-12-07: console prints device addresses (home IP + 127.0.0.1) instead of 0.0.0.0;
  `config.json` `ports` (devices/admin/https), asked on the first start in a console
  (Enter = default, each tried by binding), CLI flags override; admin page "Ports" saves
  for the next start and flags a pending restart. Prompt checked in a pty, page in
  headless Chromium.
- 2026-12-07: step 6, sign-up without a code (mara-sync). Sync panel: "Create an account"
  → server address → `sync_signup_mode` → form for open/request (email field when
  verification is on), or "Ask for a code" for invite mode and old servers (→ the code
  form, address filled in). `sync_sign_up` takes an optional code and email and returns
  `{state: active|pending|verify, status}`; new `sync_verify_email`, `sync_new_email_code`.
  Screens: "Check your email" (code, send a new one), "Waiting for approval" (Check
  again). Connect on a waiting or unverified account opens the matching screen. Encrypted
  accounts are offered their recovery code right after creation (code sign-up too).
  Checked in the real Mara Sync webview against a scratch server: request (pending, "Not
  approved yet", approve, recovery code, encrypted sync), open (plain account, synced),
  invite (→ code form → carol created), Connect on a waiting account. **Not checked:** the
  emailed-code screen (needs a real mail account: the server won't turn verification on
  without one), Android. Left in step 6: desktop "Manage server" link, emulator check.
- 2026-12-07: emulator check (Android 17, `just apk-sync-emu`, server at 10.0.2.2): request
  flow end to end (waiting, "Not approved yet", approve, recovery code, encrypted sync);
  the three server buttons stack on a phone. Driven over CDP (ANDROID.md "Driving the
  webview"). Left in step 6: the "Manage server" link (open question to the user: the admin
  page only opens on the server's own computer).
- 2026-12-07: user: email verification work paused (account codes and approval cover the
  need for now); the emailed-code screen stays built but unchecked with a real mail
  account. "Manage server" link dropped (bloat: the admin page opens only on the server's
  computer, and its port is configurable). Step 6 done.
- 2026-12-07: step 7. `SYNC-TEST.md` rewritten for v0.3.8 (admin page setup, account code,
  section 5 approval flow, section 7 internet test = step 8's script); `SELF_HOSTING.md`
  (mode labels as on the page, "Create an account" pointer, email marked untried); ADR 0024
  (the plan's decisions); ARCHITECTURE (server row + data-flow bullet). Next: step 8 with
  the user (`SYNC-TEST.md` section 7).
- 2026-12-07: user: tested the server over the internet the night before (phone on mobile
  data, https): works. Step 8 done. The code-less sign-up modes (step 6) were the
  user's "fix the other two invitation modes".
- 2026-12-07: user: storage per account. `config.json` `account_storage` (user → bytes)
  overrides `quota_bytes` in `Store::check_room`; dropped when the account is removed.
  Admin page: "used of limit (own limit)" and **Storage…** (GB, empty = server's);
  `POST /api/accounts/{user}/storage {bytes|null}` (≥ 1 MB, known accounts only). Note and
  image counts stay global. Tests: store unit test, `tests/admin.rs`; page driven in
  headless Chromium.
- 2026-12-07: review follow-ups (user: proceed). Open sign-up requires a total storage
  limit (`config::OPEN_NEEDS_TOTAL`: admin API refuses open without one and dropping it
  while open; CLI `signup open` refuses; the page asks for the total when choosing open,
  and warns on servers already open without one). The email section is hidden on the
  page unless verification is already on. Tests in `tests/admin.rs`; page in headless
  Chromium.
