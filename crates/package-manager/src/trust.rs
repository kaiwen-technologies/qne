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
use serde::{Deserialize, Serialize};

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

/// The newest accepted catalog. Its version and bytes are the floor that later
/// catalogs are compared with.
struct Cached {
    catalog: Catalog,
    payload: Vec<u8>,
    envelope: String,
}

/// Everything persisted, in one file replaced at once. A catalog is only ever
/// stored next to the root it was accepted under, so a crash cannot separate a
/// change of the catalog role from the reset of the version floor.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    root: String,
    catalog: Option<String>,
}

const STATE_FILE: &str = "state.json";
/// Both envelopes, each at most doubled by JSON string escaping.
const MAX_STATE_BYTES: usize = 2 * (MAX_ROOT_BYTES + MAX_CATALOG_BYTES) + 1024;

pub struct TrustStore {
    dir: PathBuf,
    root: Root,
    root_envelope: String,
    cached: Option<Cached>,
    _lock: File,
}

impl TrustStore {
    /// Opens the store. `embedded_root` ships inside the app and is the anchor;
    /// a stored root replaces it only if it has a higher version. A stored
    /// catalog is dropped if the two disagree about the catalog role.
    pub fn open(dir: &Path, embedded_root: &[u8]) -> Result<Self, TrustError> {
        let lock = fsutil::lock(dir)?.ok_or(TrustError::Locked)?;
        let mut store = Self {
            dir: dir.to_owned(),
            root: self_signed_root(embedded_root)?.1,
            root_envelope: text(embedded_root)?,
            cached: None,
            _lock: lock,
        };
        let Some(bytes) = fsutil::read_optional(&dir.join(STATE_FILE), MAX_STATE_BYTES)? else {
            return Ok(store);
        };
        let state: State = serde_json::from_slice(&bytes).map_err(TrustError::malformed)?;
        let stored = self_signed_root(state.root.as_bytes())?.1;
        let same_role = if stored.version > store.root.version {
            store.root = stored;
            store.root_envelope = state.root;
            true
        } else {
            stored.catalog == store.root.catalog
        };
        if let Some(text) = state.catalog.filter(|_| same_role) {
            let envelope = Envelope::decode(text.as_bytes(), MAX_CATALOG_BYTES, CATALOG_TYPE)?;
            store.verify_catalog(&envelope)?;
            store.cached = Some(Cached {
                catalog: Catalog::parse(&envelope.payload)?,
                payload: envelope.payload,
                envelope: text,
            });
        }
        Ok(store)
    }

    fn save(&self, root: &str, catalog: Option<&str>) -> Result<(), TrustError> {
        let state = State {
            root: root.to_owned(),
            catalog: catalog.map(str::to_owned),
        };
        let bytes = serde_json::to_vec(&state).map_err(TrustError::malformed)?;
        fsutil::write_atomic(&self.dir.join(STATE_FILE), &bytes)?;
        Ok(())
    }

    pub fn root_version(&self) -> u64 {
        self.root.version
    }

    /// Applies the next root. It must be one version higher and signed by a
    /// threshold of both the current and its own root keys. An expired current
    /// root may still be rotated; an expired result only blocks later steps.
    ///
    /// If the catalog role's keys or threshold change, the cached catalog and
    /// with it the version floor are forgotten, as TUF does. This is how
    /// clients recover after a stolen key published a very high version.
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
        let root_envelope = text(bytes)?;
        let keep = next.catalog == self.root.catalog;
        let catalog = self.cached.as_ref().filter(|_| keep);
        self.save(&root_envelope, catalog.map(|c| c.envelope.as_str()))?;
        self.root = next;
        self.root_envelope = root_envelope;
        if !keep {
            self.cached = None;
        }
        fsutil::failpoint("trust.saved")?;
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
        if let Some(current) = &self.cached {
            let floor = current.catalog.version;
            if catalog.version < floor {
                return Err(TrustError::Rollback {
                    current: floor,
                    got: catalog.version,
                });
            }
            if catalog.version == floor && envelope.payload != current.payload {
                return Err(TrustError::VersionReused(catalog.version));
            }
        }
        if catalog.expires_at.is_reached(now) {
            return Err(TrustError::CatalogExpired);
        }
        let text = text(bytes)?;
        self.save(&self.root_envelope, Some(&text))?;
        self.cached = Some(Cached {
            catalog,
            payload: envelope.payload,
            envelope: text,
        });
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

fn text(bytes: &[u8]) -> Result<String, TrustError> {
    String::from_utf8(bytes.to_vec()).map_err(TrustError::malformed)
}

/// Decodes a root and checks that it is signed by its own root keys.
fn self_signed_root(bytes: &[u8]) -> Result<(Envelope, Root), TrustError> {
    let envelope = Envelope::decode(bytes, MAX_ROOT_BYTES, ROOT_TYPE)?;
    let root = Root::parse(&envelope.payload)?;
    let ids: &BTreeSet<String> = &root.root.key_ids;
    envelope.verify(&root.keys, ids, root.root.threshold)?;
    Ok((envelope, root))
}
