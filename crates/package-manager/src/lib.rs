//! Update trust and package installation (ADR-0003, ADR-0006).
//!
//! The order is fixed by the types: a signed catalog yields an [`Authorized`]
//! release, and only an [`Authorized`] release can be installed.
//!
//! No network access: the caller downloads and passes bytes in. Time is passed
//! in by the caller.

mod app;
mod archive;
mod envelope;
mod fsutil;
mod metadata;
mod resolve;
mod store;
mod trust;

#[cfg(test)]
mod tests;

pub use app::{AppRelease, AppTrust, MAX_APP_BYTES};
pub use archive::{ArchiveError, Limits};
pub use metadata::{Catalog, Module, Publisher, Release, Revocation, Timestamp};
pub use resolve::{
    DependencyLookup, PermissionDiff, ResolveError, UpdateCheck, permission_diff, plan,
};
pub use store::{
    Active, DataState, DataVersion, Installed, Migration, MigrationStep, PackageStore, Recovery,
    Snapshot, StoreError, UnknownData,
};
pub use trust::{
    Authorized, Environment, MAX_CATALOG_BYTES, MAX_ROOT_BYTES, TrustError, TrustStore,
};
