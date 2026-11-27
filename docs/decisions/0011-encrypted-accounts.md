# 0011: Encrypted accounts: master key, deterministic AEAD, opaque IDs

- Date: 2026-11-20
- Status: accepted
- Decided by: user ("enter phase 2"; design in plan 0004), agent (mechanism, plan 0006)
- Affects: `crates/mara-sync/src/{keys,codec,client,engine}.rs`, `crates/mara-server`, `app/src-tauri/src/sync.rs`, `app/src/sync/panel.ts`
- Amends: ADR 0006 (mechanism made concrete), ADR 0010 (protocol gains `/v1/key`)

## Decision

- `root = Argon2id(password, salt)`; `auth = HKDF(root, "mara/auth")` logs in;
  `kek = HKDF(root, "mara/kek")` never leaves the device.
- A random 256-bit master key per account, created by its first device, stored on the
  server only wrapped with `kek` (XChaCha20-Poly1305). `PUT /v1/key` is accepted once, and
  only while the account has no notes.
- Subkeys (HKDF of the master key): `records`, `note-id`, `blob-id`, `nonce`.
- Records: `XChaCha20-Poly1305(records, nonce = HMAC(nonce-key, aad · plaintext)[..24],
  aad = server note ID, plaintext = len · local note ID · Yjs update)`. Images likewise, with
  the server image ID as `aad`.
- Server note ID = `HMAC(note-id, local ID)[..16]` as hex; server image ID =
  `HMAC(blob-id, SHA-256(bytes))`. The server no longer checks image hashes; clients do.
- The account decides the mode; the "Encrypt" switch matters only for the first device on
  an empty account. Encrypting an account that holds plain notes is refused.
- Devices keep the master key in the 0600 account file (their notes are plaintext locally
  anyway).

## Alternatives considered

- Random nonces: the server could no longer drop duplicate records, so the logs would
  grow with every compaction resend.
- An index note mapping opaque IDs to notes now: unnecessary while each record carries its
  local ID and there are no folders. It comes with folders.
- Recovery code now: useless without a password reset, which is phase 3.

## Consequences

- The server sees: account names, how many notes and images exist, their sizes, edit
  timing, and which records are identical. It never sees contents, titles or local IDs
  (tested by scanning the server's data folder).
- Forgetting the password loses server access, not notes (every device keeps them). Phase
  3 adds password change and a recovery code. Done 2026-11-27: ADR 0013.
