//! Root of trust, catalog acceptance and release authorization.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use qne_core::{ModuleId, manifest::Platform};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    Catalog, Publisher, Release, Revocation,
    envelope::{Envelope, hex},
    fsutil,
    metadata::Root,
};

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
    environment: Environment,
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
    envelope: String,
}

/// The newest catalog ever accepted. Stored apart from the catalog itself, so
/// that a cached copy that can no longer be read does not lower it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Floor {
    pub version: u64,
    pub sha256: String,
}

impl Floor {
    /// Whether `next` may follow. The same version again has to be the same content.
    pub fn check(&self, next: &Self) -> Result<(), TrustError> {
        if next.version < self.version {
            return Err(TrustError::Rollback {
                current: self.version,
                got: next.version,
            });
        }
        if next.version == self.version && next.sha256 != self.sha256 {
            return Err(TrustError::VersionReused(next.version));
        }
        Ok(())
    }
}

/// Everything persisted, in one file replaced at once. A catalog is only ever
/// stored next to the root it was accepted under, so a crash cannot separate a
/// change of the catalog role from the reset of the version floor.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    root: String,
    catalog: Option<String>,
    floor: Option<Floor>,
    /// Every revocation ever accepted. Only ever added to: nothing known to be
    /// revoked becomes usable through a later catalog or by losing one.
    #[serde(default)]
    revocations: Vec<Revocation>,
    /// Every catalog key was replaced and no catalog of the new ones has been
    /// accepted yet. The next one starts the set over.
    #[serde(default)]
    revocations_expiring: bool,
}

const STATE_FILE: &str = "state.json";
/// Both envelopes, each at most doubled by JSON string escaping, and the
/// revocations, which may take as much as one catalog.
const MAX_STATE_BYTES: usize = 2 * MAX_ROOT_BYTES + 3 * MAX_CATALOG_BYTES + 1024;

pub struct TrustStore {
    dir: PathBuf,
    root: Root,
    root_envelope: String,
    cached: Option<Cached>,
    floor: Option<Floor>,
    revocations: Vec<Revocation>,
    revocations_expiring: bool,
    _lock: File,
}

impl TrustStore {
    /// Opens the store. `embedded_root` ships inside the app and is the anchor;
    /// a stored root replaces it only if it has a higher version. The stored
    /// floor is dropped if the two share no catalog key. A cached catalog that
    /// cannot be read or verified is treated as absent.
    pub fn open(dir: &Path, embedded_root: &[u8]) -> Result<Self, TrustError> {
        let lock = fsutil::lock(dir)?.ok_or(TrustError::Locked)?;
        let mut store = Self {
            dir: dir.to_owned(),
            root: self_signed_root(embedded_root)?.1,
            root_envelope: text(embedded_root)?,
            cached: None,
            floor: None,
            revocations: Vec::new(),
            revocations_expiring: false,
            _lock: lock,
        };
        let Some(bytes) = fsutil::read_optional(&dir.join(STATE_FILE), MAX_STATE_BYTES)? else {
            return Ok(store);
        };
        let state: State = serde_json::from_slice(&bytes).map_err(TrustError::malformed)?;
        let stored = self_signed_root(state.root.as_bytes())?.1;
        let survives = if stored.version > store.root.version {
            store.root = stored;
            store.root_envelope = state.root;
            true
        } else {
            keys_survive(&stored, &store.root)
        };
        store.revocations = state.revocations;
        store.revocations_expiring = state.revocations_expiring || !survives;
        if survives {
            store.floor = state.floor;
            store.cached = state.catalog.and_then(|text| store.read_cached(text));
        }
        Ok(store)
    }

    fn read_cached(&self, text: String) -> Option<Cached> {
        let envelope = Envelope::decode(text.as_bytes(), MAX_CATALOG_BYTES, CATALOG_TYPE).ok()?;
        self.verify_catalog(&envelope).ok()?;
        let mut catalog = Catalog::parse(&envelope.payload).ok()?;
        catalog.revocations = enforced(&self.revocations, &catalog.revocations);
        Some(Cached {
            catalog,
            envelope: text,
        })
    }

    fn save(
        &self,
        root: &str,
        catalog: Option<&str>,
        floor: Option<&Floor>,
        revocations: &[Revocation],
        revocations_expiring: bool,
    ) -> Result<(), TrustError> {
        let state = State {
            root: root.to_owned(),
            catalog: catalog.map(str::to_owned),
            floor: floor.cloned(),
            revocations: revocations.to_vec(),
            revocations_expiring,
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
    /// The version floor is forgotten only if no key of the previous catalog
    /// role remains, so replacing every catalog key is how clients recover
    /// after a stolen key published a very high version. Revocations stay until
    /// then too, and the first catalog of the new keys replaces them.
    pub fn update_root(&mut self, bytes: &[u8]) -> Result<(), TrustError> {
        let next = next_root(&self.root, bytes)?;
        let root_envelope = text(bytes)?;
        let survives = keys_survive(&self.root, &next);
        let previous = std::mem::replace(&mut self.root, next);
        // A catalog the new role would not accept stops being offered.
        let cached = (self.cached.as_ref().filter(|_| survives))
            .and_then(|c| self.read_cached(c.envelope.clone()));
        let floor = self.floor.clone().filter(|_| survives);
        let expiring = self.revocations_expiring || !survives;
        let saved = self.save(
            &root_envelope,
            cached.as_ref().map(|c| c.envelope.as_str()),
            floor.as_ref(),
            &self.revocations,
            expiring,
        );
        if let Err(error) = saved {
            self.root = previous;
            return Err(error);
        }
        self.cached = cached;
        self.floor = floor;
        self.revocations_expiring = expiring;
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
        let mut catalog = Catalog::parse(&envelope.payload)?;
        let floor = Floor {
            version: catalog.version,
            sha256: hex(&Sha256::digest(&envelope.payload)),
        };
        if let Some(current) = &self.floor {
            current.check(&floor)?;
        }
        if catalog.expires_at.is_reached(now) {
            return Err(TrustError::CatalogExpired);
        }
        let text = text(bytes)?;
        let known: &[Revocation] = if self.revocations_expiring {
            &[]
        } else {
            &self.revocations
        };
        let revocations = accumulate(known, &catalog.revocations)?;
        self.save(
            &self.root_envelope,
            Some(&text),
            Some(&floor),
            &revocations,
            false,
        )?;
        self.floor = Some(floor);
        // Everything that reads the catalog sees the whole set.
        catalog.revocations = enforced(&revocations, &catalog.revocations);
        self.revocations = revocations;
        self.revocations_expiring = false;
        self.cached = Some(Cached {
            catalog,
            envelope: text,
        });
        Ok(())
    }

    fn verify_catalog(&self, envelope: &Envelope) -> Result<(), TrustError> {
        let role = &self.root.catalog;
        envelope.verify(&self.root.keys, &role.key_ids, role.threshold)
    }

    /// The last trusted catalog, for browsing. It may be expired. Its
    /// revocations include the ones kept from earlier catalogs.
    pub fn catalog(&self) -> Option<&Catalog> {
        self.cached.as_ref().map(|c| &c.catalog)
    }

    /// Why this version is revoked, according to the current catalog or a kept
    /// revocation. A later catalog of the same keys lifts nothing.
    pub fn revocation(&self, module: &ModuleId, version: &Version) -> Option<&Revocation> {
        let listed = self.catalog().and_then(|c| c.revocation(module, version));
        listed.or_else(|| self.revocations.iter().find(|r| r.covers(module, version)))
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
            environment: environment.clone(),
        })
    }

    /// Repeats an authorization against what is trusted now: a newer catalog
    /// may have revoked, replaced or withdrawn the release since.
    pub(crate) fn reauthorize(
        &self,
        earlier: &Authorized,
        now: SystemTime,
    ) -> Result<Authorized, TrustError> {
        let fresh = self.authorize(
            &earlier.module,
            &earlier.release.version,
            &earlier.environment,
            now,
        )?;
        let same = fresh.release.sha256 == earlier.release.sha256
            && fresh.release.manifest_sha256 == earlier.release.manifest_sha256;
        if same {
            Ok(fresh)
        } else {
            Err(TrustError::UnknownRelease)
        }
    }
}

/// What two revocations must share to be the same one.
fn subject(revocation: &Revocation) -> (ModuleId, String) {
    (
        revocation.module_id.clone(),
        revocation.versions.to_string(),
    )
}

/// The kept set after a catalog listing `listed`: a later reason replaces an
/// earlier one, and new ones are added while they fit. What does not fit is
/// still enforced while the current catalog lists it, so a full set never
/// blocks a catalog.
fn accumulate(known: &[Revocation], listed: &[Revocation]) -> Result<Vec<Revocation>, TrustError> {
    let size = |r: &Revocation| -> Result<usize, TrustError> {
        Ok(serde_json::to_vec(r).map_err(TrustError::malformed)?.len() + 1)
    };
    let mut all = known.to_vec();
    let mut used = 2;
    let mut places = BTreeMap::new();
    for (place, revocation) in all.iter().enumerate() {
        used += size(revocation)?;
        places.insert(subject(revocation), place);
    }
    for next in listed {
        let place = places.get(&subject(next)).copied();
        let freed = place.map_or(Ok(0), |p| size(&all[p]))?;
        let total = used - freed + size(next)?;
        if total > MAX_CATALOG_BYTES {
            continue;
        }
        used = total;
        match place {
            Some(place) => all[place].clone_from(next),
            None => {
                places.insert(subject(next), all.len());
                all.push(next.clone());
            }
        }
    }
    Ok(all)
}

/// Everything in force: what `listed` says, and what is kept besides.
fn enforced(kept: &[Revocation], listed: &[Revocation]) -> Vec<Revocation> {
    let current: BTreeSet<_> = listed.iter().map(subject).collect();
    let older = kept.iter().filter(|r| !current.contains(&subject(r)));
    listed.iter().chain(older).cloned().collect()
}

/// Whether any key of the catalog role carries over.
pub(crate) fn keys_survive(old: &Root, new: &Root) -> bool {
    !old.catalog.key_ids.is_disjoint(&new.catalog.key_ids)
}

pub(crate) fn text(bytes: &[u8]) -> Result<String, TrustError> {
    String::from_utf8(bytes.to_vec()).map_err(TrustError::malformed)
}

/// Decodes the root that follows `current`: signed by the root keys of both, one version higher.
pub(crate) fn next_root(current: &Root, bytes: &[u8]) -> Result<Root, TrustError> {
    let (envelope, next) = self_signed_root(bytes)?;
    envelope.verify(&current.keys, &current.root.key_ids, current.root.threshold)?;
    let expected = current.version + 1;
    if next.version != expected {
        return Err(TrustError::RootVersion {
            expected,
            got: next.version,
        });
    }
    Ok(next)
}

/// Decodes a root and checks that it is signed by its own root keys.
pub(crate) fn self_signed_root(bytes: &[u8]) -> Result<(Envelope, Root), TrustError> {
    let envelope = Envelope::decode(bytes, MAX_ROOT_BYTES, ROOT_TYPE)?;
    let root = Root::parse(&envelope.payload)?;
    let ids: &BTreeSet<String> = &root.root.key_ids;
    envelope.verify(&root.keys, ids, root.root.threshold)?;
    Ok((envelope, root))
}
