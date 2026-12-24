//! Encrypted per-profile storage: SQLCipher with a raw random key, one bounded writer thread,
//! owner-versioned migrations, and (on Windows) key protection, recovery, backup and restore.
//!
//! This is a host-internal API. Modules never receive a connection or raw SQL access.

mod db;
#[cfg(windows)]
mod dpapi;
mod envelope;
mod error;
mod key;
#[cfg(windows)]
mod profile;

pub use db::{Database, Schema};
pub use envelope::RecoveryEnvelope;
pub use error::Error;
pub use key::DatabaseKey;
#[cfg(windows)]
pub use profile::{Profile, StagedRestore};
