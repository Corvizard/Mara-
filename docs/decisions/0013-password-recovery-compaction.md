# 0013: Password change, recovery code, and client-side log compaction

- Date: 2026-11-27
- Status: accepted
- Decided by: agent, during unattended work the user asked for (plan 0008)
- Affects: **mara-sync** and **mara-server** only. `crates/mara-sync/src/{keys,client,engine}.rs`,
  `crates/mara-server/src/{store,lib}.rs`, `app/src-tauri/src/sync.rs`, `app/src/sync/panel.ts`

## Context

Phase 2 (ADR 0011) left three gaps: the password couldn't be changed, a forgotten password
on an encrypted account meant losing server access, and the server's record logs only
grew (ADR 0010).

## Decision

- **Password change** re-wraps the master key for the new password. Notes are never
  re-encrypted. The proof (old login key, or recovery login key) goes in the request body,
  not a session token, so a stolen token can't change the password. The change ends every
  session of that user; other devices then get "wrong username or password" until the user
  connects them again.
- **Account file** `users/<user>.json` holds salt, login hash, wrapped master key and the
  recovery entry, written atomically (temp file + rename) under a lock, so they always
  change together. The legacy `<user>.key` is still read and is dropped on the next write.
- **Recovery code**: 20 random bytes shown once as 32 Crockford base32 characters in groups
  of 4. It is high-entropy, so HKDF suffices (no Argon2): `rauth = HKDF(code,
  "mara/recovery-auth")`, `rkek = HKDF(code, "mara/recovery-kek")`. The server stores
  `SHA-256(rauth)` and the master key wrapped with `rkek`. A new code replaces the old one;
  a password change leaves the code valid (it wraps the same master key).
- **Plain accounts** have no master key and no recovery code; the server admin resets them
  with `mara-server add-user`. That command refuses encrypted accounts, because a password
  set there couldn't unwrap the master key.
- **Compaction** is done by a client (ADR 0005), because only clients can read encrypted
  records. After a pass, a device that has pulled every record and has nothing unpushed
  uploads its full state as one sealed record when the note has at least 200 live records
  (`PUT /v1/notes/{id}/snapshot?upto=N`). The server replaces records `first..N` with it.
  Record numbers stay stable: a compacted log starts with the header `MRL1` + u64 first
  number, and pulls answer with `x-mara-first`.

## Alternatives considered

- *Re-encrypt every note on password change:* slow, and it buys nothing, since the master
  key never left the devices.
- *Argon2 for the recovery code:* only needed for low-entropy secrets; the code has 160 bits.
- *Server-side compaction:* impossible on encrypted accounts without the key (ADR 0003).
- *Renumbering records after compaction:* every device's `pulled` counter would break.
  Stable numbers let a lagging device simply receive the snapshot.

## Consequences

- A device whose password was changed elsewhere stops syncing until reconnected; nothing
  is lost meanwhile.
- Records dropped by compaction leave the server's dedup set. A device that loses its sync
  state and re-sends everything appends duplicates, which the next compaction folds.
- Server image blobs are never collected: the server can't tell which are still used on
  encrypted accounts.
- No login rate limiting. Online guessing of weak passwords stays possible; a reverse
  proxy can limit it (`docs/SELF_HOSTING.md`).
