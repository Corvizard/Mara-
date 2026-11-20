# Plan: Sync phase 2: encrypted targets

- status: done (user: "enter phase 2", 2026-11-20; design approved in plan 0004)
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-20
- builds: **mara-sync** and **mara-server** only. `mara` is untouched (boundary check).

## Goal

A server account can be **encrypted**: the server stores only ciphertext and can't read
note contents, titles, images, or local note IDs. It stays invisible to the user: the same
server address, username and password, plus an "Encrypt my notes" switch (on by default)
that only matters for the first device on an empty account.

## Design (refines plan 0004; differences called out)

**Keys.** `root = Argon2id(password, salt)`. `auth = HKDF(root, "mara/auth")` (login, as
now). `kek = HKDF(root, "mara/kek")` never leaves the device. A random 256-bit **master
key** is created by the first device and stored on the server wrapped with `kek`
(XChaCha20-Poly1305). Subkeys from the master key (HKDF): `records`, `note-id`,
`blob-id`, `nonce`.

**What is encrypted.**
- *Records:* body = `XChaCha20-Poly1305(records key, nonce, local-note-id-len · local-note-id · Yjs update)`.
  The nonce is synthetic: `HMAC(nonce key, plaintext)`, truncated to 24 bytes. That makes
  encryption deterministic, revealing only "same record". The server can still drop
  duplicates, which matters because compaction makes devices resend records.
- *Note IDs on the server:* `HMAC(note-id key, local-id)`, truncated to 32 hex characters.
  Every device maps a note to the same opaque ID, and the server learns nothing from it
  (local IDs contain creation times).
- *Images:* stored under `HMAC(blob-id key, SHA-256(bytes))` and encrypted like records.

**Difference from plan 0004: no index note yet.** The index note was meant to hide folder
names and map opaque IDs back to notes. Each encrypted record already carries its local
note ID, so a device can map an unknown server note from its first record. Mara has no
folders yet. The index note arrives with folders.

**Difference from plan 0004: recovery code moves to phase 3.** A recovery code is only
useful with a way to reset the password, and that is phase 3 (password change). Until
then, a forgotten password loses *server* access only: every device still holds its notes
locally.

**Account mode.** Decided once per account, by the first device to connect.
- Server already has a wrapped key → encrypted.
- No key and the account already has notes → plain. If the switch was on, connecting
  refuses with a clear message rather than silently staying plain (ADR 0006: never fall
  back silently).
- Empty account → the switch decides.
- The server accepts a key only while the account has no notes (HTTP 409 otherwise).

**On the device.** The account file (0600) also stores the master key. Local note files are
plaintext on the device anyway, so this exposes nothing that disk access wouldn't already.

**Server changes.** `GET|PUT /v1/keys` (the wrapped master key, an opaque blob). Blob
uploads are no longer checked against SHA-256 (ciphertext can't be), so clients verify
images after download (they already do).

## Dependencies

`chacha20poly1305` 0.11 and `hmac` 0.13 (RustCrypto, MIT/Apache-2.0; `hmac` is already in the
tree via `hkdf`), and `getrandom` in mara-sync (master key; already in the tree). All in
plan 0004's table; none reach `mara`.

## Steps

- [x] 1. `mara-sync::keys`: derive `auth` + `kek` together; wrap/unwrap the master key; subkeys. Tests.
- [x] 2. `mara-sync::codec`: `Plain` and `Encrypted` (server IDs, records, image IDs and bodies). Tests: round trip, tamper rejected, deterministic, ID mismatch rejected.
- [x] 3. Server: `/v1/keys` (409 once notes exist); drop the hash check on image upload. Tests.
- [x] 4. Engine works in server IDs via the codec; `client::connect()` decides the account mode. Tests: two encrypted devices (everything from phase 1, encrypted); **the server's data folder contains no plaintext** (titles, text, image bytes, local IDs); a plain client can't join an encrypted account; "encrypt" on an account with plain notes is refused.
- [x] 5. App: the switch, "Encrypted" shown in the status, account file with the master key.
- [x] 6. Real-app check (app instance + command-line device, encrypted), docs (ADR 0011, SELF_HOSTING.md, ARCHITECTURE, STATUS).

## Risks

- Deterministic encryption reveals when two records are identical. Accepted: it's what
  lets the server drop duplicates, and it reveals nothing about contents.
- Sizes and timing of records stay visible to the server (inherent to this design).

## Log

- 2026-11-20: written; execution started.
- 2026-11-20: done (`2f7fcd3` + docs). Wire endpoint is `/v1/key` (singular). Tests: key wrap/unwrap; codec round trip, determinism, tamper, wrong-note and wrong-account rejection; server key rules (once, empty account only); every two-device scenario plain *and* encrypted; second device follows the account's mode; encrypt-on-plain refused; **no plaintext on an encrypted server** (folder names and file contents scanned; proven sensitive: fails when records are left unencrypted). The first scan sanity check failed because plain note IDs live in folder *names*; the scan now covers names too.
  - **Real app:** `mara-sync` connected through its own `sync_connect` (Encrypt on) to a fresh server, so the account became encrypted (`alice.key`, account file 0600 with the master key). A command-line device with Encrypt *off* was made to follow the account's encryption, read the app's note, and its live edit appeared in the app. The server's folder (names + contents) contains none of the titles, texts or local IDs.
