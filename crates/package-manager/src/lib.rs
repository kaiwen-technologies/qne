//! Update trust and package installation (ADR-0003, ADR-0006).
//!
//! A signed catalog yields an [`Authorized`] release.
//!
//! No network access: the caller downloads and passes bytes in. Time is passed
//! in by the caller.

mod envelope;
mod fsutil;
mod metadata;
mod trust;

#[cfg(test)]
mod tests;

pub use metadata::{Catalog, Module, Publisher, Release, Revocation, Timestamp};
pub use trust::{
    Authorized, Environment, MAX_CATALOG_BYTES, MAX_ROOT_BYTES, TrustError, TrustStore,
};
