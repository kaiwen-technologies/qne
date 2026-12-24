//! Root of trust, catalog acceptance and release authorization.

use std::{
    collections::BTreeSet,
    fs::File,
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use qne_core::{ModuleId, manifest::Platform};
use semver::Version;

use crate::{Catalog, Publisher, Release, Timestamp, envelope::Envelope, fsutil, metadata::Root};

pub const MAX_ROOT_BYTES: usize = 64 * 1024;
pub const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;

const ROOT_TYPE: &str = "application/vnd.qne.root.v1+json";
const CATALOG_TYPE: &str = "application/vnd.qne.catalog.v1+json";

#[derive(Debug, thiserror::Error)]
pub enum TrustError {
    #[error("metadata is too large")]
    TooLarge,
    #[error("metadata is malformed: {0}")]
    Malformed(String),
    #[error("metadata has the wrong payload type")]
    PayloadType,
    #[error("metadata breaks a rule: {0}")]
    Invalid(String),
    #[error("{valid} of {required} required signatures are valid")]
    Threshold { valid: usize, required: usize },
    #[error("root version must be {expected}, got {got}")]
    RootVersion { expected: u64, got: u64 },
    #[error("the root of trust has expired")]
    RootExpired,
    #[error("the catalog has expired")]
    CatalogExpired,
    #[error("catalog version {got} is older than {current}")]
    Rollback { current: u64, got: u64 },
    #[error("catalog version {0} was seen before with different content")]
    VersionReused(u64),
    #[error("there is no trusted catalog")]
    NoCatalog,
    #[error("the catalog has no such release")]
    UnknownRelease,
    #[error("the release is revoked: {0}")]
    Revoked(String),
    #[error("the release does not fit this app, SDK or platform")]
    Incompatible,
    #[error("another process is using the trust store")]
    Locked,
    #[error("trust store: {0}")]
    Io(#[from] io::Error),
}

impl TrustError {
    pub(crate) fn malformed(error: impl std::fmt::Display) -> Self {
        Self::Malformed(error.to_string())
    }

    /// A stable name, used by the shared trust vectors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooLarge => "too-large",
            Self::Malformed(_) => "malformed",
            Self::PayloadType => "payload-type",
            Self::Invalid(_) => "invalid",
            Self::Threshold { .. } => "threshold",
            Self::RootVersion { .. } => "root-version",
            Self::RootExpired => "root-expired",
            Self::CatalogExpired => "catalog-expired",
            Self::Rollback { .. } => "rollback",
            Self::VersionReused(_) => "version-reused",
            Self::NoCatalog => "no-catalog",
            Self::UnknownRelease => "unknown-release",
            Self::Revoked(_) => "revoked",
            Self::Incompatible => "incompatible",
            Self::Locked => "locked",
            Self::Io(_) => "io",
        }
    }
}

/// What a release has to be compatible with.
#[derive(Debug, Clone)]
pub struct Environment {
    pub core_version: Version,
    pub sdk_version: Version,
    pub platform: Platform,
}

impl Environment {
    pub(crate) fn accepts(&self, release: &Release) -> bool {
        release.core_range.matches(&self.core_version)
            && release.sdk_range.matches(&self.sdk_version)
            && release.platforms.contains(&self.platform)
    }
}

/// A release that the signed catalog allows to be installed. Only
/// [`TrustStore::authorize`] creates one.
#[derive(Debug, Clone)]
pub struct Authorized {
    pub(crate) module: ModuleId,
    pub(crate) publisher: Publisher,
    pub(crate) release: Release,
    pub(crate) expires_at: Timestamp,
}

impl Authorized {
    pub fn module(&self) -> &ModuleId {
        &self.module
    }

    /// What to download, including its URL and size.
    pub fn release(&self) -> &Release {
        &self.release
    }

    pub fn publisher(&self) -> &Publisher {
        &self.publisher
    }
}

struct Cached {
    catalog: Catalog,
    envelope: Envelope,
}

/// The newest catalog ever accepted, kept even if it can no longer be trusted,
/// so that a key rotation cannot be used to roll the version back.
struct Floor {
    version: u64,
    payload: Vec<u8>,
}

pub struct TrustStore {
    dir: PathBuf,
    root: Root,
    cached: Option<Cached>,
    floor: Option<Floor>,
    _lock: File,
}

impl TrustStore {
    /// Opens the store. `embedded_root` ships inside the app and is the anchor;
    /// a stored root replaces it only if it has a higher version.
    pub fn open(dir: &Path, embedded_root: &[u8]) -> Result<Self, TrustError> {
        let lock = fsutil::lock(dir)?.ok_or(TrustError::Locked)?;
        let mut root = self_signed_root(embedded_root)?.1;
        if let Some(bytes) = fsutil::read_optional(&dir.join("root.json"), MAX_ROOT_BYTES)? {
            let stored = self_signed_root(&bytes)?.1;
            if stored.version > root.version {
                root = stored;
            }
        }
        let mut store = Self {
            dir: dir.to_owned(),
            root,
            cached: None,
            floor: None,
            _lock: lock,
        };
        if let Some(bytes) = fsutil::read_optional(&dir.join("catalog.json"), MAX_CATALOG_BYTES)? {
            let envelope = Envelope::decode(&bytes, MAX_CATALOG_BYTES, CATALOG_TYPE)?;
            let catalog = Catalog::parse(&envelope.payload)?;
            store.floor = Some(Floor {
                version: catalog.version,
                payload: envelope.payload.clone(),
            });
            if store.verify_catalog(&envelope).is_ok() {
                store.cached = Some(Cached { catalog, envelope });
            }
        }
        Ok(store)
    }

    pub fn root_version(&self) -> u64 {
        self.root.version
    }

    /// Applies the next root. It must be one version higher and signed by a
    /// threshold of both the current and its own root keys. An expired current
    /// root may still be rotated; an expired result only blocks later steps.
    pub fn update_root(&mut self, bytes: &[u8]) -> Result<(), TrustError> {
        let (envelope, next) = self_signed_root(bytes)?;
        envelope.verify(
            &self.root.keys,
            &self.root.root.key_ids,
            self.root.root.threshold,
        )?;
        let expected = self.root.version + 1;
        if next.version != expected {
            return Err(TrustError::RootVersion {
                expected,
                got: next.version,
            });
        }
        fsutil::write_atomic(&self.dir.join("root.json"), bytes)?;
        self.root = next;
        // A catalog signed only by retired keys stops being trusted at once.
        if let Some(cached) = &self.cached
            && self.verify_catalog(&cached.envelope).is_err()
        {
            self.cached = None;
        }
        Ok(())
    }

    /// Verifies a downloaded catalog and makes it the current one. On any error
    /// the previous catalog stays, in memory and on disk.
    pub fn update_catalog(&mut self, bytes: &[u8], now: SystemTime) -> Result<(), TrustError> {
        let envelope = Envelope::decode(bytes, MAX_CATALOG_BYTES, CATALOG_TYPE)?;
        if self.root.expires_at.is_reached(now) {
            return Err(TrustError::RootExpired);
        }
        self.verify_catalog(&envelope)?;
        let catalog = Catalog::parse(&envelope.payload)?;
        if let Some(floor) = &self.floor {
            if catalog.version < floor.version {
                return Err(TrustError::Rollback {
                    current: floor.version,
                    got: catalog.version,
                });
            }
            if catalog.version == floor.version && envelope.payload != floor.payload {
                return Err(TrustError::VersionReused(catalog.version));
            }
        }
        if catalog.expires_at.is_reached(now) {
            return Err(TrustError::CatalogExpired);
        }
        fsutil::write_atomic(&self.dir.join("catalog.json"), bytes)?;
        self.floor = Some(Floor {
            version: catalog.version,
            payload: envelope.payload.clone(),
        });
        self.cached = Some(Cached { catalog, envelope });
        Ok(())
    }

    fn verify_catalog(&self, envelope: &Envelope) -> Result<(), TrustError> {
        let role = &self.root.catalog;
        envelope.verify(&self.root.keys, &role.key_ids, role.threshold)
    }

    /// The last trusted catalog, for browsing. It may be expired.
    pub fn catalog(&self) -> Option<&Catalog> {
        self.cached.as_ref().map(|c| &c.catalog)
    }

    /// The catalog, only if it may still be used to install.
    pub(crate) fn current_catalog(&self, now: SystemTime) -> Result<&Catalog, TrustError> {
        let catalog = self.catalog().ok_or(TrustError::NoCatalog)?;
        if self.root.expires_at.is_reached(now) {
            return Err(TrustError::RootExpired);
        }
        if catalog.expires_at.is_reached(now) {
            return Err(TrustError::CatalogExpired);
        }
        Ok(catalog)
    }

    /// Permits installing one release. Prereleases are not offered.
    pub fn authorize(
        &self,
        module: &ModuleId,
        version: &Version,
        environment: &Environment,
        now: SystemTime,
    ) -> Result<Authorized, TrustError> {
        let catalog = self.current_catalog(now)?;
        let entry = catalog.module(module).ok_or(TrustError::UnknownRelease)?;
        let release = entry
            .releases
            .iter()
            .find(|r| r.version == *version && r.version.pre.is_empty())
            .ok_or(TrustError::UnknownRelease)?;
        if let Some(revocation) = catalog.revocation(module, version) {
            return Err(TrustError::Revoked(revocation.reason.clone()));
        }
        if !environment.accepts(release) {
            return Err(TrustError::Incompatible);
        }
        let publisher = catalog
            .publisher(&entry.publisher)
            .ok_or(TrustError::UnknownRelease)?;
        Ok(Authorized {
            module: module.clone(),
            publisher: publisher.clone(),
            release: release.clone(),
            expires_at: catalog.expires_at.min(self.root.expires_at),
        })
    }
}

/// Decodes a root and checks that it is signed by its own root keys.
fn self_signed_root(bytes: &[u8]) -> Result<(Envelope, Root), TrustError> {
    let envelope = Envelope::decode(bytes, MAX_ROOT_BYTES, ROOT_TYPE)?;
    let root = Root::parse(&envelope.payload)?;
    let ids: &BTreeSet<String> = &root.root.key_ids;
    envelope.verify(&root.keys, ids, root.root.threshold)?;
    Ok((envelope, root))
}
