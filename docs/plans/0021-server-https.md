# Plan: Built-in HTTPS for mara-server (internet sync without a proxy)

- status: in-progress
- owner: claude-opus-5-5 · created: 2026-12-06

## Goal

A general user can make their own `mara-server` reachable over the internet with HTTPS and
no extra software: forward one port on their router, start the server with one flag, and
type the address into Mara Sync. Certificates are obtained and renewed automatically.

User (2026-12-06): **port forwarding is the default** way to expose the server; Tailscale,
Cloudflare Tunnel and others are the user's choice, documented but not built in. HTTPS
must be seamless.

## Context and constraints

- Today the server speaks plain HTTP; `docs/SELF_HOSTING.md` §4 asks for Caddy, a domain
  and DNS. Too much for a general audience.
- **Let's Encrypt issues certificates for bare IP addresses** since 2026-01-15 (general
  availability), only under the opt-in `shortlived` profile (160 h, about 6 days), validated
  by HTTP-01 or TLS-ALPN-01 (letsencrypt.org/2026/01/15/6day-and-ip-general-availability).
  So no domain is needed: `https://203.0.113.7` works with a public certificate.
- Validation always arrives at **external port 443** (TLS-ALPN-01) or 80 (HTTP-01). With
  TLS-ALPN-01 the one forwarded port both proves control and serves Mara: router 443 →
  this computer's server port (any; default 8443 so no root is needed).
- Crypto rule (AGENTS.md §10): well-reviewed libraries; the server already uses tokio and
  axum; rustls+ring are in the workspace (plan 0020).
- Privacy principle: no third-party calls without the user choosing them. Let's Encrypt is
  contacted only in HTTPS mode, which the user turns on.
- Plain HTTP stays for home networks (`serve` without `--https`), unchanged.

## Prior art

- KB `lan-https-certificates.md:12-26` (clients reject self-signed certificates; alert 46):
  a reason to use a public CA rather than self-signed.
- Libraries checked 2026-12-06: `rustls-acme` 0.15.4 (no profiles, no IP identifiers:
  can't do IP certificates); **`instant-acme` 0.8.6** (Apache-2.0; profiles, `Identifier::Ip`,
  TLS-ALPN-01, `ring` feature): the candidate. **`igd-next` 0.18** (MIT, UPnP IGD: public
  address + port mapping, `aio_tokio`). Both need approval (ask per dependency).

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Server CLI | `crates/mara-server/src/main.rs` | `serve` flags |
| Server HTTP | `crates/mara-server/src/lib.rs` (router) | serve the same router over TLS |
| Guide | `docs/SELF_HOSTING.md` §3–5, `docs/SYNC-TEST.md` | user steps |
| App | `app/src/sync/panel.ts` `insecure()` | warnings stay right for https |

## Approach

- `mara-server serve --https [address]`; `address` is a domain or a public IP, or left out.
  - **Left out (default): ask the router (UPnP IGD, `igd-next`)** for its public address
    and to forward external port 443 to this server; the mapping is renewed while the
    server runs and removed when it stops. If the router doesn't answer or refuses (UPnP
    off, several routers in a row), fall back to **the user typing the address and
    forwarding the port by hand**, with the start-up message saying exactly that.
    No third-party "what is my IP" service (user: too far).
  - **Domain** (user's own, DNS pointing at their address): the normal 90-day certificate,
    same validation, same port; survives a changed home address via DNS. An IP address
    gets the 6-day `shortlived` certificate.
  - Listens with TLS on `--listen` (default `0.0.0.0:8443` in HTTPS mode).
  - On start, and when a third of the certificate's life remains, orders a certificate
    from Let's Encrypt with TLS-ALPN-01, answered on the same listener (the ACME ALPN
    `acme-tls/1` gets the challenge certificate; everything else gets the real one).
    IP addresses use the `shortlived` profile (required); domains the default.
  - Certificate, key and ACME account in `<data>/tls/` (0600). A valid one is reused at
    start, so restarts don't hit Let's Encrypt's rate limits.
  - `--staging` uses Let's Encrypt's staging server (for testing; untrusted certificate).
- **Plain-language failures** at start: if validation fails, print what to check (router
  forwards external port 443 to this computer's port 8443; the address is this network's
  public address; "your router's internet address differs from it" means the provider
  shares one address among customers (CGNAT) and port forwarding can't work: see the
  alternatives in the guide).
- **Guide** (`SELF_HOSTING.md` rewritten around three steps): install, forward port 443,
  `mara-server serve --https <your address>`. Then "Other ways" (Tailscale, Cloudflare
  Tunnel, a reverse proxy) as short documented options. Dynamic home IPs: an IP certificate
  follows a changed IP automatically only if the server is restarted with the new address,
  and every device must be updated; a (free) dynamic DNS name avoids both: documented.
- The app needs no change for a public certificate; verify the `http://` warning logic and
  error messages for TLS failures read well.

## Steps

- [x] 1. ACME + TLS serving in `crates/mara-server` (`tls.rs`; `main.rs` flags), against
  Let's Encrypt **staging**; tests with a local ACME test server if practical (`pebble`), at
  least unit tests for renewal timing and storage.
- [ ] 2. UPnP (`upnp.rs`): public address, port mapping with renewal and removal, CGNAT
  check, fallback messages. Checked against this PC's router.
- [ ] 3. Failure messages and `--staging`; `SELF_HOSTING.md`, `SYNC-TEST.md` internet part.
- [ ] 4. Real test with the user: `--https` with UPnP, and once with the port forwarded by
  hand and `--https <public IP>` (production), phone on mobile data connects to `https://<public IP>`.
- [ ] 5. ADR 0023, ARCHITECTURE, STATUS; `just check`.

## Verification

- `cargo test -p mara-server`; staging certificate obtained for this PC's public address.
- Phone on mobile data (Wi-Fi off) syncs with `https://<public IP>`; `curl -v` shows the
  Let's Encrypt chain; renewal path exercised by a short forced renewal in a test.

## Risks and open questions

- **CGNAT**: some providers (many mobile/fiber ISPs) don't give a public address; port
  forwarding is then impossible. We detect and explain; the fix is outside Mara.
- **Public address discovery** (decided 2026-12-06): UPnP default, typed address as the
  fallback, no third-party lookup. Routers with only NAT-PMP/PCP (some Apple, some ISP
  boxes) fall back to typing; `crab_nat` (MIT) could add them later.
- UPnP opens a port on the user's router: only the one mapping, only while the server
  runs, with a description naming Mara; the guide says so.
- **CGNAT detection**: the router's UPnP public address in 100.64.0.0/10 or a private range
  means the provider shares the address: say so plainly at start.
- Server builds for Windows/macOS (a user hosting on their own desktop) are not in this
  plan; today the server ships for Linux only.
- Binding 443 directly needs root/capabilities; default 8443 plus the router mapping avoids
  it (a VPS without a router can use `--listen 0.0.0.0:443` with the systemd capability in
  the guide).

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
