//! Mara sync: key derivation, the wire format, and (feature `client`) the sync client.
//!
//! Compiled into the `mara-sync` build and `mara-server`, never into `mara` (ADR 0007).
//! Design: `docs/plans/0004-sync-design.md`; phase 1 (plain sync): plan 0005.

pub mod codec;
pub mod keys;
pub mod proto;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "client")]
pub mod engine;
#[cfg(feature = "client")]
pub mod peer;
