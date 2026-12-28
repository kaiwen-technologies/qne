//! Encrypted per-profile storage: SQLCipher with a raw random key, one bounded writer thread,
//! owner-versioned migrations, and (on Windows) key protection, recovery, backup and restore.
//!
//! This is a host-internal API. Modules never receive a connection or raw SQL access.
//!
//! The recovery envelope is private: sealing a new one outside a profile would leave it and the
//! copy in the database disagreeing, and repairing would bring back the old passphrase.
//!
//! ```compile_fail
//! use qne_storage::RecoveryEnvelope;
//! ```

mod db;
#[cfg(windows)]
mod dpapi;
// Used by `profile`, which is Windows-only.
#[cfg_attr(not(windows), allow(dead_code))]
mod envelope;
mod error;
mod key;
#[cfg(windows)]
mod profile;

pub use db::{Database, Schema};
pub use error::Error;
pub use key::DatabaseKey;
#[cfg(windows)]
pub use profile::{Profile, StagedRestore, is_backup};
