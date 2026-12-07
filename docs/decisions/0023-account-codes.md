# 0023: Accounts are added by a host-named, single-use code; the owner sets the password

- Date: 2026-12-07
- Status: accepted
- Decided by: user (flow), agent (details)
- Affects: `crates/mara-server/src/config.rs` (invites), `src/lib.rs` (`/v1/signup`),
  `admin/admin.js` (Add an account), `app/src/sync/panel.ts` (I have an account code)

## Context

v0.3.6 let the host create accounts on the admin page by typing a password. The host then
knows everyone's password, and on an encrypted account the password derives the key: the
host could read notes. The app had no way to enter a code from the host.

## Decision

The user's flow: the host enters a username and gets a code; the person enters username
and code in Mara Sync and chooses the password; only the derived login key (and a fresh
salt) reaches the server, which creates the account.

- A code is bound to its username (stored hashed with the name in `invites.json`), works
  once, for 7 days, and reserves the name: a code-less sign-up can't take it. A new code
  for the same name replaces the old one.
- A code works in every sign-up mode and skips approval, email verification and the
  hourly sign-up limit: the host vouches for the person. Wrong codes count as failed logins.
- The admin page's password form is removed. `add-user` (CLI) stays, for scripts.

## Alternatives considered

- Code-only (no username, the person picks one): the user wanted the host to name accounts;
  a name-bound code is also useless if it leaks alone.
- Keep the host-set password with a forced change on first login: the host still knows the
  first password, and an encrypted account's key would be derived from it at least once.

## Consequences

Older unnamed invite codes still work for any name. The "invite" sign-up mode now means
"only with a code". The client needs `sync_sign_up` (mara-sync only, ADR 0007).
