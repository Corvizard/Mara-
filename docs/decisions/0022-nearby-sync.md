# 0022: Nearby sync between paired devices, next to server sync

- Date: 2026-12-06
- Status: accepted
- Decided by: user (two sync paradigms, code pairing, one group, short code without a
  PAKE, tray off by default, ask per dependency) with agent
- Affects: `crates/mara-sync/src/peer.rs`, `peer/` (`group.rs`, `link.rs`, `nearby.rs`),
  `app/src-tauri/src/nearby.rs`, `tray.rs`, `background.rs`, `app/src-tauri/plugins/nearby/`,
  `app/src/sync/panel.ts`; mara-sync only (ADR 0007)

## Context

The user wants two ways to sync: through a self-hosted server (ADR 0010) and directly
between their own devices on the same network, with no server; a phone coming home should
pick up the PC's changes without being opened. The first idea, "the device with the latest
update pushes", loses concurrent edits; notes are CRDTs, so both sides can merge instead.

## Decision

- **Exchange** (`peer.rs`): per note, each device remembers the file token (length:mtime)
  it and the peer had at their last meeting; changed notes swap Yjs diffs both ways and
  merge. A receiver appends only when the diff adds something (`Note::is_news`), since every
  diff carries the whole delete set. Deletion travels only for notes unchanged since the
  last meeting; an edit beats a delete.
- **Identity and group** (`peer/group.rs`): an Ed25519 key per device; the group is members
  plus removed keys, merged by union whenever two members meet (removal wins, newest name
  wins). One group: every paired device syncs with every other.
- **Transport** (`peer/link.rs`): TLS 1.3 (rustls, ring) with raw public keys (RFC 7250);
  membership is checked after the handshake, before any note moves.
- **Pairing** (`peer/nearby.rs`): a 4-character code (Crockford base32, ~20 bits), single
  use, 2 minutes, 3 wrong tries end it; each side proves the code with an HMAC over both
  keys seen in the handshake.
- **Discovery and schedule** (`app/src-tauri/src/nearby.rs`): mDNS `_mara._tcp` (mdns-sd),
  remembered addresses, a typed address as fallback; sync after a local edit and every
  15 s (the lower key calls; the higher waits while it is being called).
- **Staying alive:** desktop tray (`tray.rs`) and Android foreground service of type
  `connectedDevice` (`background.rs`, plugin `SyncService`), both off by default.

## Alternatives considered

- *Latest device pushes*: overwrites concurrent edits; CRDT merge has no loser.
- *Yjs state vectors to find what's new*: they ignore deletions; file tokens per peer don't.
- *A PAKE (spake2) for pairing*: resists an active attacker guessing the code during
  pairing; the user chose a short code instead ("just living in the local network"). Risk
  accepted: an active attacker on the same network during the pairing minute (posing as
  the device showing the code: forged mDNS entry or ARP spoofing) learns the code from the
  joiner's proof by trying all ~10^6 codes offline, then can pair with the real device and
  receive its notes. Confirmed and accepted again after the security review (user,
  2026-12-06: pairing is never internet-exposed and brief); docs say to pair on a trusted
  network. Revisit if pairing ever happens across networks.
- *Certificates (rcgen)*: raw public keys need no certificate machinery.
- *Android `dataSync` service*: capped at 6 h a day since Android 15.

## Consequences

- Records arriving from a peer are pushed to the server like local ones, so both paradigms
  combine. Server and nearby passes share one notes lock.
- Plain `mara` has none of it (`just boundary`).
- A removed device is refused before groups are swapped, so it can't learn it was removed;
  it sees "pair again". Pairing again needs a new key (Leave).
- Android 17 needs `ACCESS_LOCAL_NETWORK` (asked on first LAN use); the multicast lock is
  held while the app runs.
