# Plan: Sync phase 3: password change, recovery code, server compaction

- status: done
- owner: Claude Code / claude-opus-5-5 · created: 2026-11-26

## Goal

1. Change an account's password from the app. Notes are never re-encrypted (plan 0004
   §Keys).
2. An optional recovery code on encrypted accounts. It resets a forgotten password
   without losing access to the server copy (ADR 0006).
3. Server logs stop growing forever: a device uploads a snapshot that replaces a note's
   old records (ADR 0005: compaction is client-side).

## Context and constraints

- Builds: **mara-sync** and **mara-server** only. Nothing here enters `mara` (`just
  boundary`).
- No new crates. Uses only the existing RustCrypto primitives (HKDF, XChaCha20-Poly1305,
  SHA-256) through `keys.rs` and `codec.rs`. No invented constructions.
- The user asked for unattended work (2026-11-26). This plan is not waiting for approval;
  the decisions below are recorded in ADR 0012's successor, ADR 0013.

## Context map

| Area | File(s) / sections | Why |
|------|--------------------|-----|
| Keys | `crates/mara-sync/src/keys.rs` | Recovery code and its keys |
| Client | `crates/mara-sync/src/client.rs` (`connect`, `Client`) | New requests and flows |
| Engine | `crates/mara-sync/src/engine.rs` (`sync_once`, `Local`) | First index on pull; snapshot upload |
| Server | `crates/mara-server/src/{store,lib,main}.rs` | User file, endpoints, log header |
| App | `app/src-tauri/src/sync.rs` (commands), `lib.rs` (registration), `app/src/sync/panel.ts` | UI |
| Tests | `crates/mara-server/tests/two_devices.rs` | End-to-end |

## Approach

**Account file** (`users/<user>.json`): gains `key` (the wrapped master key, hex; replaces
`<user>.key`, which is still read) and `recovery: { auth_hash, key }`. All writes go to a
temporary file followed by a rename, under a lock. That way the salt, `auth_hash` and
wrapped key always change together: if a crash fell between two writes, the new password
would log in but fail to unwrap the master key.

**Password change:** `POST /v1/password {user, old_auth | recovery_auth, salt, auth, key?}`.
- The proof is in the body rather than a session token, so a stolen token can't change the
  password.
- `key` (the master key, wrapped under the new password) is required on encrypted
  accounts and refused on plain ones.
- The change ends every session of that user. Other devices then fail to log in and show
  "wrong username or password" until the new password is entered there.

**Recovery code:** 20 random bytes, shown once as 32 Crockford base32 characters in groups
of 4. It is high-entropy, so HKDF suffices (no Argon2):
`rauth = HKDF(code, "mara/recovery-auth")` and `rkek = HKDF(code, "mara/recovery-kek")`.
- `PUT /v1/recovery {auth, key}` (signed in, encrypted accounts only) stores
  `SHA-256(rauth)` and the master key wrapped with `rkek`. A new code replaces the old one.
- `POST /v1/recovery/key {user, recovery_auth}` returns that wrapped key.
- Reset: fetch it, unwrap it with `rkek`, then `POST /v1/password` with `recovery_auth`
  and the new password.
- Plain accounts have no master key; their admin resets them with `mara-server add-user`.
  That command now refuses to replace an encrypted account's password, which would lock
  its data.

**Compaction:**
- Record numbers stay stable. A compacted log starts with a header: the magic `MRL1`
  followed by a u64 for the first record's number. As a u32 the magic is larger than
  `MAX_RECORD`, so a legacy log can never start with it.
- `PUT /v1/notes/{id}/snapshot?upto=N` (body: one frame) replaces records `first..N` with
  that one record, numbered `N-1`.
- Pulls answer with an `x-mara-first` header, and the client sets `pulled = first + len`.
  A device further behind than the snapshot gets the snapshot; a device ahead of it never
  sees it.
- The note list gains `first`.
- A device uploads a snapshot after a pass when the note has at least `COMPACT_AT` = 200
  live records, everything is pulled (`pulled == count`), and nothing is unpushed. Its
  full local state then contains every record below `pulled`.
- The snapshot is sealed like any record, so encrypted servers still see only ciphertext.

## Steps

- [x] 1. `keys.rs`: `RecoveryCode` (generate, display, tolerant parse) and `recovery_keys`.
      Unit tests.
- [x] 2. Server `store.rs`: user file with `key`/`recovery`, atomic writes, legacy `.key`
      read, `change_password`, `set_recovery`, `recovery_key`, tokens ended on a password
      change; log header, `first`, logical numbering, `snapshot`. `set_user` refuses
      encrypted accounts. Unit tests.
- [x] 3. Server `lib.rs`: endpoints plus `x-mara-first`, and `first` in the list.
- [x] 4. `client.rs`: `pull` returns `(first, records)`, `snapshot`, `change_password`,
      `set_recovery`, `recover`. `engine.rs`: pulled bookkeeping, `Local::snapshot`,
      compaction after a pass.
- [x] 5. `two_devices.rs`: password change (other device refused, then works with the new
      one); recovery (forgotten password → new one, notes still decrypt); compaction
      (log shrinks, a lagging device and a fresh device converge, still no plaintext).
- [x] 6. App: `sync_change_password`, `sync_new_recovery_code`, `sync_recover`, and
      `AppLocal::snapshot`. Panel: change password, new recovery code (shown once),
      "Forgot password?" form.
- [x] 7. Docs: ADR 0013, `SELF_HOSTING.md`, ADR 0010/0011 consequence notes,
      ARCHITECTURE, STATUS. Run `just check`.

## Verification

`just check` (Rust tests including two_devices, clippy for both feature sets, UI tests,
boundary). A manual app check with a local server: `just server` plus `just run-sync`.

## Risks and open questions

- Records dropped by compaction leave the server's dedup set. A device that loses its
  sync state and re-sends everything appends duplicates; the next compaction folds them.
- Server image blobs are never collected: the server can't tell which are still used on
  encrypted accounts. Out of scope.
- No login rate limiting. Recovery codes are 160-bit and passwords cost one Argon2id per
  guess, but online guessing of weak passwords stays possible (a reverse proxy can limit
  it). Noted in SELF_HOSTING.

## Log

- 2026-11-26: written; executing unattended at the user's request.
- 2026-11-27: steps 1–5 found uncommitted from the previous session; `cargo fmt` was the
  only fix needed, and all their tests pass. Step 6: app commands and panel. The panel's
  forms are sub-views that sync status updates don't redraw, so typing isn't wiped. The
  recovery code is shown on two lines of four groups. Checked with a throwaway Playwright
  script on the sync bundle with a mocked `invoke` (recover, change password with a
  mismatch check, new code), not on the real webview. Step 7: ADR 0013, SELF_HOSTING,
  ADR 0010/0011 notes, ARCHITECTURE. `just check` passes.
- 2026-11-27: **real-app check** (two real `mara-sync` instances, scratch server, driven
  through WebKit's remote inspector with `scripts/dev/wk-eval.mjs`; docs/dev/WORKFLOW.md
  "Real webview"). A connected with Encrypt on, made a recovery code (server file gained
  `recovery`; the code view survived a sync pass), titled a note. B connected and decrypted
  it. A changed the password (a wrong current password was refused first), and B got "wrong
  username or password". B used Forgot password? with the code pasted on two lines,
  reconnected encrypted and still had the note. A was then refused, reconnected with the new
  password, and received B's edit. 210 title edits on A's open note: its server log turned
  into a compacted `MRL1` log of 1009 bytes, and B converged on the last title. No title text
  in the server's file names or contents.
