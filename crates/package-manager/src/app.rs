//! Which version Qne itself may be updated to (ADR-0018). The same envelope, root and rules as for
//! the module list, with a root of its own and another payload type.

use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
    time::SystemTime,
};

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    TrustError,
    envelope::{Envelope, hex},
    fsutil,
    metadata::{Root, Timestamp, check_header, invalid, is_https_url, is_lower_hex, unique_map},
    trust::{Floor, MAX_ROOT_BYTES, keys_survive, next_root, self_signed_root, text},
};

pub const MAX_APP_BYTES: usize = 64 * 1024;
/// The specification asks for less than 20 MB. A mistake must not fill the disk.
const MAX_INSTALLER_BYTES: u64 = 200_000_000;
const APP_TYPE: &str = "application/vnd.qne.app.v1+json";
const STATE_FILE: &str = "state.json";
/// Both envelopes, each at most doubled by JSON string escaping.
const MAX_STATE_BYTES: usize = 2 * MAX_ROOT_BYTES + 2 * MAX_APP_BYTES + 1024;

/// One version of Qne for Windows x64.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppRelease {
    pub version: Version,
    /// Of the installer.
    pub sha256: String,
    pub size: u64,
    pub url: String,
    /// Language code to what is new, as plain text.
    #[serde(deserialize_with = "unique_map")]
    pub notes: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct App {
    schema_version: u32,
    /// Counts what was signed, unlike the version of Qne.
    version: u64,
    expires_at: Timestamp,
    release: AppRelease,
}

impl App {
    fn parse(payload: &[u8]) -> Result<Self, TrustError> {
        let app: Self = serde_json::from_slice(payload).map_err(TrustError::malformed)?;
        check_header(app.schema_version, app.version)?;
        let release = &app.release;
        if !release.version.pre.is_empty() || !release.version.build.is_empty() {
            return Err(invalid("only plain versions are offered"));
        }
        if !is_lower_hex(&release.sha256, 64) || !is_https_url(&release.url) {
            return Err(invalid("digest or url is not acceptable"));
        }
        if release.size == 0 || release.size > MAX_INSTALLER_BYTES {
            return Err(invalid("size of the installer out of range"));
        }
        Ok(app)
    }
}

struct Cached {
    app: App,
    envelope: String,
}

/// Replaced at once, like the state of the module list.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    root: String,
    app: Option<String>,
    floor: Option<Floor>,
}

pub struct AppTrust {
    dir: PathBuf,
    root: Root,
    root_envelope: String,
    cached: Option<Cached>,
    floor: Option<Floor>,
    _lock: File,
}

impl AppTrust {
    /// `embedded_root` ships inside the app. A stored one replaces it only if it has a higher
    /// version. A damaged state is dropped: otherwise no update could ever repair it. What is
    /// offered then may be older than what was seen before, but neither expired nor older than the
    /// Qne that asks.
    pub fn open(dir: &Path, embedded_root: &[u8]) -> Result<Self, TrustError> {
        let lock = fsutil::lock(dir)?.ok_or(TrustError::Locked)?;
        let mut trust = Self {
            dir: dir.to_owned(),
            root: self_signed_root(embedded_root)?.1,
            root_envelope: text(embedded_root)?,
            cached: None,
            floor: None,
            _lock: lock,
        };
        let bytes = match fsutil::read_optional(&dir.join(STATE_FILE), MAX_STATE_BYTES) {
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => None,
            read => read?,
        };
        let state = bytes.and_then(|bytes| serde_json::from_slice::<State>(&bytes).ok());
        let Some((state, stored)) = state.and_then(|state| {
            let root = self_signed_root(state.root.as_bytes()).ok()?.1;
            Some((state, root))
        }) else {
            return Ok(trust);
        };
        let survives = if stored.version > trust.root.version {
            trust.root = stored;
            trust.root_envelope = state.root;
            true
        } else {
            keys_survive(&stored, &trust.root)
        };
        if survives {
            trust.floor = state.floor;
            trust.cached = state.app.and_then(|text| trust.read(text));
        }
        Ok(trust)
    }

    fn read(&self, envelope: String) -> Option<Cached> {
        let app = self.verify(envelope.as_bytes()).ok()?.1;
        Some(Cached { app, envelope })
    }

    fn verify(&self, bytes: &[u8]) -> Result<(Vec<u8>, App), TrustError> {
        let envelope = Envelope::decode(bytes, MAX_APP_BYTES, APP_TYPE)?;
        let role = &self.root.catalog;
        envelope.verify(&self.root.keys, &role.key_ids, role.threshold)?;
        let app = App::parse(&envelope.payload)?;
        Ok((envelope.payload, app))
    }

    fn save(
        &self,
        root: &str,
        cached: Option<&Cached>,
        floor: Option<&Floor>,
    ) -> Result<(), TrustError> {
        let state = State {
            root: root.to_owned(),
            app: cached.map(|cached| cached.envelope.clone()),
            floor: floor.cloned(),
        };
        let bytes = serde_json::to_vec(&state).map_err(TrustError::malformed)?;
        Ok(fsutil::write_atomic(&self.dir.join(STATE_FILE), &bytes)?)
    }

    pub fn root_version(&self) -> u64 {
        self.root.version
    }

    /// The rules of [`crate::TrustStore::update_root`]: one version higher, signed by the old and
    /// the new root keys, and the floor is forgotten only if every signing key was replaced.
    pub fn update_root(&mut self, bytes: &[u8]) -> Result<(), TrustError> {
        let next = next_root(&self.root, bytes)?;
        let root_envelope = text(bytes)?;
        let survives = keys_survive(&self.root, &next);
        let previous = std::mem::replace(&mut self.root, next);
        let cached = (self.cached.as_ref().filter(|_| survives))
            .and_then(|cached| self.read(cached.envelope.clone()));
        let floor = self.floor.clone().filter(|_| survives);
        if let Err(error) = self.save(&root_envelope, cached.as_ref(), floor.as_ref()) {
            self.root = previous;
            return Err(error);
        }
        self.root_envelope = root_envelope;
        self.cached = cached;
        self.floor = floor;
        Ok(())
    }

    /// Verifies what was downloaded and makes it the current one. On any error the previous one
    /// stays, in memory and on disk.
    pub fn update(&mut self, bytes: &[u8], now: SystemTime) -> Result<(), TrustError> {
        if self.root.expires_at.is_reached(now) {
            return Err(TrustError::RootExpired);
        }
        let (payload, app) = self.verify(bytes)?;
        let next = Floor {
            version: app.version,
            sha256: hex(&Sha256::digest(&payload)),
        };
        if let Some(floor) = &self.floor {
            floor.check(&next)?;
        }
        if app.expires_at.is_reached(now) {
            return Err(TrustError::CatalogExpired);
        }
        let cached = Cached {
            app,
            envelope: text(bytes)?,
        };
        self.save(&self.root_envelope, Some(&cached), Some(&next))?;
        self.cached = Some(cached);
        self.floor = Some(next);
        Ok(())
    }

    /// What may be installed over `installed`, if anything.
    pub fn offer(&self, installed: &Version, now: SystemTime) -> Option<&AppRelease> {
        let app = &self.cached.as_ref()?.app;
        let expired = self.root.expires_at.is_reached(now) || app.expires_at.is_reached(now);
        (!expired && app.release.version > *installed).then_some(&app.release)
    }
}
