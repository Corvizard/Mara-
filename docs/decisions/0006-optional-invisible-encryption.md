# 0006: Encryption is optional and invisible; keys come from the login password

- Date: 2026-11-20
- Status: accepted
- Decided by: user (optional, invisible, derived keys); agent (mechanism)
- Affects: Rust core crypto and key handling; sync server auth; amends 0003

## Context

Forcing encryption frustrates people who just want to self-host (for example, those who want readable files
on their own server). Where encryption is on, the user should barely notice it: no key
files or passphrases beyond what they already enter.

## Decision

- **Optional per sync target.** A sync connection is either *encrypted* (zero-knowledge,
  per ADR 0003) or *plain* (server stores readable files). Default: encrypted, since it costs
  the user nothing extra (agent's choice; easy to flip). Purely local use needs neither.
- **No extra secrets.** The key is derived from the account password the user already
  types: `Argon2id(password, per-user salt)` → a key-encryption key, which unwraps a random
  **master key** stored (wrapped) on the server. Changing the password re-wraps the master key;
  notes are not re-encrypted.
- **Server never learns the password or key.** Authentication uses a separate value derived
  from the password (domain-separated KDF output), not the password itself.
- **New devices:** logging in with the same password is the whole setup.
- **Recovery:** a forgotten password means the data cannot be decrypted. Offer an *optional*
  recovery code at setup; never required.

## Alternatives considered

- Keys from non-secret user traits or behaviour: guessable and low in entropy, so anyone who knows the
  user could decrypt their data. Rejected.
- Separate passphrase or key file: secure, but the user friction this decision exists to avoid.
- Mandatory encryption (0003 as written): rejected by the user.

## Consequences

- Security of encrypted targets equals password strength: enforce a sensible minimum and
  use strong Argon2id parameters, tuned so phones are not too slow.
- The core must support both storage modes behind one interface; plain mode must never be
  silently selected for a target configured as encrypted.
- Use well-reviewed crypto libraries only (for example RustCrypto `argon2`, an AEAD such as
  XChaCha20-Poly1305), each subject to dependency approval.
