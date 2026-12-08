# 0024: mara-server reaches the internet by itself: built-in HTTPS, an admin page, sign-up modes

- Date: 2026-12-07
- Status: accepted
- Decided by: user (direction, defaults), agent (details), plan 0021
- Affects: `crates/mara-server` (`tls.rs`, `upnp.rs`, `internet.rs`, `admin.rs` + `admin/`,
  `config.rs`, `limits.rs`, `email.rs`, `lib.rs` `/v1/signup*`), `app/src/sync/panel.ts`
  (Create an account), `docs/SELF_HOSTING.md`

## Context

Until plan 0021 the server spoke plain HTTP and accounts were made from a terminal with a
typed password. Syncing from outside the home needed a reverse proxy and a certificate set
up by hand, and the app refuses `http://` to public addresses (review R3). The user wanted
a general user to run a server, reach it over HTTPS and add people, with devices needing
only address, username and password: no fingerprints, no extra software.

## Decision

- **HTTPS is built in**: Let's Encrypt via ACME TLS-ALPN-01 on the serving listener
  (`instant-acme`), for a domain or a bare IP (short-lived certificates), renewed and
  swapped live. Port forwarding is the default way in: UPnP first, by hand when the router
  refuses (most refuse external 443: KB `home-server-reachability.md`). No third-party
  "what is my IP" lookups. Tunnels and existing web servers are documented, not built in.
- **One admin page** on a loopback-only listener (default `127.0.0.1:8788`): setup link,
  admin password, accounts, sign-up mode, limits, internet access, ports. Not reachable
  from Mara Sync (user, 2026-12-07: a link only works on the server's own computer).
- **Sign-up modes** in `config.json`: `request` (default: the admin approves), `invite`
  (only with an account code, ADR 0023), `open`. Mara Sync "Create an account" asks the
  server's mode first and shows the matching form. Optional email verification exists on
  the server and in the app but is paused (user, 2026-12-07), untried with real mail.
- **Hardening for an open server**: throttled wrong passwords and sign-ups, connection and
  body limits, a memory budget, per-account quotas, session lifetimes, image collection
  (plan 0021 "Security").

## Alternatives considered

- Pinned server key on a high port (no certificate authority): needs fingerprints on
  devices; the user ruled out anything beyond address, username and password.
- Require a reverse proxy (Caddy, Cloudflare): extra software and knowledge; kept as a
  documented option for people who already run one.
- Admin through the CLI only: not usable for a general user; the CLI stays for scripts.

## Consequences

- The server now carries TLS, ACME, UPnP and SMTP code (`instant-acme`, `igd-next`,
  `lettre`); `mara` and the app are unaffected (ADR 0007).
- Behind a tunnel or proxy all clients share one address, so per-address limits act
  globally (documented; a `--trusted-proxy` option was offered, not built).
- Server and devices must be updated together (image collection and trimmed notes need the
  new client rule).
- A bare-IP certificate lasts about 6 days: renewal must keep working, and a changed public
  address needs a new setup.
