//! Installed packages on disk.
//!
//! ```text
//! <root>/lock
//! <root>/modules/<id>/active.json    what runs; replaced atomically
//! <root>/modules/<id>/journal.json   the operation in progress
//! <root>/modules/<id>/retained.json  what owned the data of an uninstalled module
//! <root>/modules/<id>/versions/<digest prefix>/   never modified
//! <root>/modules/<id>/staging/       scratch
//! <root>/data/<id>/                  module data
//! ```
//!
//! Every operation writes its journal entry first. Writing `active.json` is the
//! commit point of an install: [`PackageStore::recover`] undoes an install that
//! stopped before it and completes every other operation. After a successful
//! recovery a module is entirely in the old or entirely in the new state.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use qne_core::{
    ModuleId,
    manifest::{self, Manifest, ManifestError, PermissionRequest, Runtime, is_safe_relative_path},
    module_state::Health,
};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::{
    ArchiveError, Authorized, Limits, TrustError, TrustStore, archive,
    envelope::hex,
    fsutil::{self, failpoint},
};

const MAX_RECORD_BYTES: usize = 1 << 20;

/// One installed version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Installed {
    pub version: Version,
    pub sha256: String,
    pub publisher: String,
    pub data_schema_version: u32,
    pub dependencies: BTreeMap<ModuleId, VersionReq>,
    pub permissions: Vec<PermissionRequest>,
}

impl Installed {
    fn new(manifest: Manifest, sha256: String) -> Self {
        Self {
            version: manifest.version,
            sha256,
            publisher: manifest.publisher,
            data_schema_version: manifest.data_schema_version,
            dependencies: manifest.dependencies,
            permissions: manifest.permissions,
        }
    }
}

/// The active record of a module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Active {
    pub current: Installed,
    /// Kept until `current` is confirmed healthy.
    pub previous: Option<Installed>,
    pub confirmed: bool,
}

/// The data change that comes with a version change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationStep {
    pub module: ModuleId,
    /// Not written to the journal: it is derived from where the store is now.
    #[serde(skip)]
    pub data_dir: PathBuf,
    /// The version that wrote the existing data, installed or since removed.
    /// `None` when there has been none.
    pub from: Option<(Version, u32)>,
    pub to: (Version, u32),
}

/// Changes module data. The process can stop at any instant inside any method,
/// so an implementation must keep these promises:
///
/// - `migrate` changes nothing before a snapshot of the data is complete and
///   durable.
/// - `restore` puts the snapshot back. It does nothing if there is no snapshot,
///   and can be repeated after stopping half way.
/// - `discard` removes the snapshot and can be repeated.
///
/// The snapshot stays until the new version is confirmed or rolled back.
pub trait Migration {
    fn migrate(&mut self, step: &MigrationStep) -> io::Result<()>;
    fn restore(&mut self, step: &MigrationStep) -> io::Result<()>;
    fn discard(&mut self, step: &MigrationStep) -> io::Result<()>;
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
enum Journal {
    /// Only staging has been touched.
    Staging,
    /// The package is verified; data and `active.json` may be changing.
    Verified {
        step: MigrationStep,
        to: Installed,
    },
    Confirm {
        step: MigrationStep,
    },
    Rollback {
        step: MigrationStep,
    },
    Uninstall,
    DeleteData,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("another process is using the package store")]
    Locked,
    #[error("an interrupted operation on {0} has to be recovered first")]
    RecoveryRequired(ModuleId),
    #[error("{0} cannot be used as a directory name on Windows")]
    UnusableId(ModuleId),
    #[error(transparent)]
    Trust(#[from] TrustError),
    /// The module's records are damaged. It must not run, and what it depends
    /// on is unknown. Install it again, or uninstall it; its data stays.
    #[error("the records of {0} are damaged")]
    Corrupted(ModuleId),
    #[error("package size or digest does not match the catalog")]
    Digest,
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error("manifest digest does not match the catalog")]
    ManifestDigest,
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("manifest {0} does not match the catalog")]
    Mismatch(&'static str),
    #[error("only an official publisher may use the official namespace or trusted runtime")]
    NotOfficial,
    #[error("{installed} is installed; {target} is not newer")]
    NotNewer { installed: Version, target: Version },
    #[error("data belongs to publisher {0:?}")]
    PublisherChanged(String),
    #[error("data schema {data} is newer than the package's {package}")]
    DataSchemaDowngrade { data: u32, package: u32 },
    #[error("dependency {0} {1} is not installed")]
    MissingDependency(ModuleId, VersionReq),
    #[error("dependency cycle through {0}")]
    Cycle(ModuleId),
    #[error("{0} depends on the installed version")]
    RequiredBy(ModuleId),
    #[error("the new version has to be confirmed or rolled back first")]
    Unconfirmed,
    #[error("nothing is waiting for confirmation")]
    NothingPending,
    #[error("the module is not installed")]
    NotInstalled,
    #[error("the module is still installed")]
    StillInstalled,
    #[error("package store: {0}")]
    Io(#[from] io::Error),
}

pub struct PackageStore {
    root: PathBuf,
    limits: Limits,
    /// One process at a time; `&mut self` serializes operations within it.
    _lock: File,
}

impl PackageStore {
    /// Opens the store. Call [`Self::recover`] before using any module.
    pub fn open(root: &Path, limits: Limits) -> Result<Self, StoreError> {
        let lock = fsutil::lock(root)?.ok_or(StoreError::Locked)?;
        fs::create_dir_all(root.join("modules"))?;
        fs::create_dir_all(root.join("data"))?;
        Ok(Self {
            root: root.to_owned(),
            limits,
            _lock: lock,
        })
    }

    /// Where a module keeps its data. Survives uninstall.
    pub fn data_dir(&self, id: &ModuleId) -> PathBuf {
        self.root.join("data").join(id.as_str())
    }

    /// The extracted files of an installed version.
    pub fn package_dir(&self, id: &ModuleId, installed: &Installed) -> PathBuf {
        let name = installed.sha256.get(..32).unwrap_or(&installed.sha256);
        self.module_dir(id).join("versions").join(name)
    }

    fn module_dir(&self, id: &ModuleId) -> PathBuf {
        self.root.join("modules").join(id.as_str())
    }

    /// The active record. Fails while an operation is unfinished, so that code
    /// is never loaded next to half-migrated data.
    pub fn active(&self, id: &ModuleId) -> Result<Option<Active>, StoreError> {
        check_usable(id)?;
        if self.read_record::<Journal>(id, "journal.json")?.is_some() {
            return Err(StoreError::RecoveryRequired(id.clone()));
        }
        self.read_record(id, "active.json")
    }

    /// Every installed module's current version, whether or not it is pending
    /// recovery. For dependency planning, not for loading code. Modules with
    /// damaged records are left out; see [`Self::health`].
    pub fn installed(&self) -> Result<BTreeMap<ModuleId, Installed>, StoreError> {
        Ok(self
            .records()?
            .into_iter()
            .map(|(id, active)| (id, active.current))
            .collect())
    }

    /// The readable records. One damaged module must not stop the others.
    fn records(&self) -> Result<BTreeMap<ModuleId, Active>, StoreError> {
        let mut out = BTreeMap::new();
        for id in self.module_ids()? {
            match self.read_record::<Active>(&id, "active.json") {
                Ok(Some(active)) => {
                    out.insert(id, active);
                }
                Ok(None) | Err(StoreError::Corrupted(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(out)
    }

    /// The health of every module that is installed or damaged. Only a
    /// `Healthy` module may run.
    pub fn health(&self, trust: &TrustStore) -> Result<BTreeMap<ModuleId, Health>, StoreError> {
        let mut health = BTreeMap::new();
        let mut needs = BTreeMap::new();
        for id in self.module_ids()? {
            let state = match self.active(&id) {
                Ok(None) => continue,
                Ok(Some(active)) => {
                    let revoked = trust.revocation(&id, &active.current.version).is_some();
                    needs.insert(id.clone(), active.current);
                    if revoked {
                        Health::Revoked
                    } else {
                        Health::Healthy
                    }
                }
                Err(
                    StoreError::Corrupted(_)
                    | StoreError::RecoveryRequired(_)
                    | StoreError::UnusableId(_),
                ) => Health::Corrupted,
                Err(error) => return Err(error),
            };
            health.insert(id, state);
        }
        // Repeat so that a problem reaches modules further up.
        loop {
            let blocked: Vec<ModuleId> = needs
                .iter()
                .filter(|(id, installed)| {
                    health.get(id) == Some(&Health::Healthy)
                        && installed.dependencies.iter().any(|(on, range)| {
                            health.get(on) != Some(&Health::Healthy)
                                || !needs.get(on).is_some_and(|d| range.matches(&d.version))
                        })
                })
                .map(|(id, _)| id.clone())
                .collect();
            if blocked.is_empty() {
                return Ok(health);
            }
            health.extend(
                blocked
                    .into_iter()
                    .map(|id| (id, Health::MissingDependency)),
            );
        }
    }

    fn module_ids(&self) -> Result<Vec<ModuleId>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.root.join("modules"))? {
            if let Some(Ok(id)) = entry?.file_name().to_str().map(str::parse) {
                out.push(id);
            }
        }
        out.sort();
        Ok(out)
    }

    fn read_record<T: DeserializeOwned>(
        &self,
        id: &ModuleId,
        name: &str,
    ) -> Result<Option<T>, StoreError> {
        let path = self.module_dir(id).join(name);
        let corrupted = || StoreError::Corrupted(id.clone());
        let bytes = fsutil::read_optional(&path, MAX_RECORD_BYTES).map_err(|e| {
            if e.kind() == io::ErrorKind::InvalidData {
                corrupted()
            } else {
                e.into()
            }
        })?;
        bytes
            .map(|bytes| serde_json::from_slice(&bytes).map_err(|_| corrupted()))
            .transpose()
    }

    /// What the files of a damaged module still say about who owns its data:
    /// the newest of the extracted manifests and the retained record.
    fn salvage(&self, id: &ModuleId) -> Result<Option<Installed>, StoreError> {
        let mut found = match self.read_record::<Installed>(id, "retained.json") {
            Ok(found) => Vec::from_iter(found),
            Err(StoreError::Corrupted(_)) => Vec::new(),
            Err(error) => return Err(error),
        };
        if let Ok(entries) = fs::read_dir(self.module_dir(id).join("versions")) {
            for entry in entries.flatten() {
                let path = entry.path().join("manifest.json");
                let manifest = fsutil::read_optional(&path, manifest::MAX_BYTES)
                    .ok()
                    .flatten()
                    .and_then(|bytes| Manifest::from_json(&bytes).ok());
                if let Some(manifest) = manifest.filter(|m| m.id == *id) {
                    let digest = entry.file_name().to_string_lossy().into_owned();
                    found.push(Installed::new(manifest, digest));
                }
            }
        }
        Ok(found.into_iter().max_by(|a, b| {
            (a.data_schema_version, &a.version).cmp(&(b.data_schema_version, &b.version))
        }))
    }

    /// Keeps the owner of a damaged module's data on record.
    fn retain_salvaged(&self, id: &ModuleId) -> Result<(), StoreError> {
        if let Some(owner) = self.salvage(id)? {
            self.write_record(id, "retained.json", &owner)?;
        }
        Ok(())
    }

    fn write_record(&self, id: &ModuleId, name: &str, value: &impl Serialize) -> io::Result<()> {
        let bytes = serde_json::to_vec(value)?;
        fsutil::write_atomic(&self.module_dir(id).join(name), &bytes)
    }

    /// Verifies `package` and makes it the current version, unconfirmed.
    /// `trust` is asked again, so a revocation since `authorize` still counts.
    /// This is also how a damaged module is repaired.
    pub fn install(
        &mut self,
        release: &Authorized,
        trust: &TrustStore,
        package: impl Read,
        now: SystemTime,
        migration: &mut dyn Migration,
    ) -> Result<Installed, StoreError> {
        let release = &trust.reauthorize(release, now)?;
        let id = &release.module;
        check_usable(id)?;
        let target = &release.release.version;
        let (active, damaged) = match self.active(id) {
            Ok(active) => (active, false),
            Err(StoreError::Corrupted(_)) => (None, true),
            Err(error) => return Err(error),
        };
        let from = match &active {
            Some(active) if !active.confirmed => return Err(StoreError::Unconfirmed),
            Some(active) => Some(active.current.clone()),
            None => None,
        };
        if let Some(from) = &from
            && target.cmp_precedence(&from.version).is_le()
        {
            return Err(StoreError::NotNewer {
                installed: from.version.clone(),
                target: target.clone(),
            });
        }
        fs::create_dir_all(self.module_dir(id))?;
        if damaged {
            // On disk before the files it was read from can change.
            self.retain_salvaged(id)?;
        } else {
            self.sweep(id, active.as_ref());
        }
        self.write_record(id, "journal.json", &Journal::Staging)?;
        let result = self.stage_and_activate(release, trust, package, from, migration);
        match result {
            Ok(installed) => Ok(installed),
            Err(error) => {
                // The same path a restart would take. If it fails too, the
                // journal stays and the caller is told to recover.
                self.recover_module(id, migration)?;
                // A failure after the commit point leaves the new version.
                match self.active(id) {
                    Ok(Some(active))
                        if active.current.version == *target
                            && active.current.sha256 == release.release.sha256 =>
                    {
                        Ok(active.current)
                    }
                    _ => Err(error),
                }
            }
        }
    }

    fn stage_and_activate(
        &self,
        release: &Authorized,
        trust: &TrustStore,
        package: impl Read,
        from: Option<Installed>,
        migration: &mut dyn Migration,
    ) -> Result<Installed, StoreError> {
        let id = &release.module;
        let staging = self.module_dir(id).join("staging");
        fsutil::remove_dir(&staging)?;
        fs::create_dir_all(&staging)?;
        failpoint("install.staging")?;

        // Verify a private copy, so the source cannot change underneath.
        let copy = staging.join("package.wmod");
        self.copy_verified(release, package, &copy)?;
        failpoint("install.copied")?;
        let files = staging.join("files");
        let manifest = archive::extract(&copy, &files, &self.limits)?;
        let (to, owner) = self.check_manifest(release, trust, &manifest, from.as_ref())?;

        let step = self.step(id, owner.as_ref(), &to);
        let journal = Journal::Verified {
            step: step.clone(),
            to: to.clone(),
        };
        self.write_record(id, "journal.json", &journal)?;
        failpoint("install.verified")?;

        let destination = self.package_dir(id, &to);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fsutil::remove_dir(&destination)?;
        fsutil::rename(&files, &destination)?;
        failpoint("install.moved")?;

        fs::create_dir_all(&step.data_dir)?;
        migration.migrate(&step)?;
        failpoint("install.migrated")?;

        let active = Active {
            current: to.clone(),
            previous: from,
            confirmed: false,
        };
        self.write_record(id, "active.json", &active)?;
        failpoint("install.activated")?;

        fsutil::remove_dir(&staging)?;
        failpoint("install.cleaned")?;
        fsutil::remove_file(&self.module_dir(id).join("journal.json"))?;
        Ok(to)
    }

    fn copy_verified(
        &self,
        release: &Authorized,
        package: impl Read,
        to: &Path,
    ) -> Result<(), StoreError> {
        let expected = release.release.size;
        if expected > self.limits.package_bytes {
            return Err(ArchiveError::Limit("package size").into());
        }
        let mut package = package.take(expected + 1);
        let mut file = File::create(to)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0; 16 * 1024];
        let mut length = 0;
        loop {
            let count = package.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            length += count as u64;
            hasher.update(&buffer[..count]);
            file.write_all(&buffer[..count])?;
        }
        file.sync_all()?;
        if length != expected || hex(&hasher.finalize()) != release.release.sha256 {
            return Err(StoreError::Digest);
        }
        Ok(())
    }

    /// Everything that depends on the manifest or on other modules.
    fn check_manifest(
        &self,
        release: &Authorized,
        trust: &TrustStore,
        bytes: &[u8],
        from: Option<&Installed>,
    ) -> Result<(Installed, Option<Installed>), StoreError> {
        let id = &release.module;
        let expected = &release.release;
        if hex(&Sha256::digest(bytes)) != expected.manifest_sha256 {
            return Err(StoreError::ManifestDigest);
        }
        let manifest = Manifest::from_json(bytes)?;
        let differences = [
            (manifest.id != *id, "id"),
            (manifest.version != expected.version, "version"),
            (manifest.publisher != release.publisher.id, "publisher"),
            (manifest.sdk_range != expected.sdk_range, "sdkRange"),
            (manifest.core_range != expected.core_range, "coreRange"),
            (manifest.platforms != expected.platforms, "platforms"),
            (manifest.permissions != expected.permissions, "permissions"),
        ];
        if let Some((_, field)) = differences.iter().find(|(differs, _)| *differs) {
            return Err(StoreError::Mismatch(field));
        }
        let privileged = id.as_str().starts_with("official.")
            || matches!(manifest.runtime, Runtime::Trusted { .. });
        if privileged && !release.publisher.official {
            return Err(StoreError::NotOfficial);
        }

        // Data outlives versions, so it constrains what may take it over.
        let owner = match from {
            Some(from) => Some(from.clone()),
            None => self.read_record::<Installed>(id, "retained.json")?,
        };
        if let Some(owner) = &owner {
            if owner.publisher != manifest.publisher {
                return Err(StoreError::PublisherChanged(owner.publisher.clone()));
            }
            if owner.data_schema_version > manifest.data_schema_version {
                return Err(StoreError::DataSchemaDowngrade {
                    data: owner.data_schema_version,
                    package: manifest.data_schema_version,
                });
            }
        }

        self.check_dependencies(&manifest.dependencies)?;
        for dependency in manifest.dependencies.keys() {
            if let Some(active) = self.active(dependency)?
                && let Some(revocation) = trust.revocation(dependency, &active.current.version)
            {
                return Err(TrustError::Revoked(revocation.reason.clone()).into());
            }
        }
        let records = self.records()?;
        check_dependents(&records, id, &manifest.version)?;
        let mut pending: Vec<&ModuleId> = manifest.dependencies.keys().collect();
        let mut seen = BTreeSet::new();
        while let Some(next) = pending.pop() {
            if next == id {
                return Err(StoreError::Cycle(id.clone()));
            }
            if seen.insert(next)
                && let Some(record) = records.get(next)
            {
                pending.extend(versions(record).flat_map(|v| v.dependencies.keys()));
            }
        }

        Ok((Installed::new(manifest, expected.sha256.clone()), owner))
    }

    fn check_dependencies(&self, needs: &BTreeMap<ModuleId, VersionReq>) -> Result<(), StoreError> {
        for (dependency, range) in needs {
            // `active` refuses a dependency whose own state is unsettled.
            if !self
                .active(dependency)?
                .is_some_and(|d| range.matches(&d.current.version))
            {
                return Err(StoreError::MissingDependency(
                    dependency.clone(),
                    range.clone(),
                ));
            }
        }
        Ok(())
    }

    /// Accepts the current version and drops the previous one.
    pub fn confirm(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let active = self.active(id)?.ok_or(StoreError::NotInstalled)?;
        if active.confirmed {
            return Err(StoreError::NothingPending);
        }
        let step = self.step(id, active.previous.as_ref(), &active.current);
        self.run(id, &Journal::Confirm { step }, migration)
    }

    /// Returns to the previous version and its data, or removes a first install.
    /// Data written since the update is lost with it. A revoked previous
    /// version is refused: the module then stays as it is, not runnable if the
    /// current version is revoked too.
    pub fn rollback(
        &mut self,
        id: &ModuleId,
        trust: &TrustStore,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let active = self.active(id)?.ok_or(StoreError::NotInstalled)?;
        if active.confirmed {
            return Err(StoreError::NothingPending);
        }
        let records = self.records()?;
        match &active.previous {
            Some(previous) => {
                if let Some(revocation) = trust.revocation(id, &previous.version) {
                    return Err(TrustError::Revoked(revocation.reason.clone()).into());
                }
                self.check_dependencies(&previous.dependencies)?;
                check_dependents(&records, id, &previous.version)?;
            }
            None => check_unused(&records, id)?,
        }
        let owner = match &active.previous {
            Some(previous) => Some(previous.clone()),
            None => self.read_record(id, "retained.json")?,
        };
        let step = self.step(id, owner.as_ref(), &active.current);
        self.run(id, &Journal::Rollback { step }, migration)
    }

    /// Removes the package. Data stays. Works on a damaged module too.
    pub fn uninstall(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        match self.active(id) {
            Ok(None) => return Err(StoreError::NotInstalled),
            Ok(Some(active)) if !active.confirmed => return Err(StoreError::Unconfirmed),
            Ok(Some(_)) | Err(StoreError::Corrupted(_)) => {}
            Err(error) => return Err(error),
        }
        check_unused(&self.records()?, id)?;
        self.run(id, &Journal::Uninstall, migration)
    }

    /// Deletes the data of an uninstalled module. The caller must have the
    /// user's explicit confirmation; this cannot be undone.
    pub fn delete_data(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        if self.active(id)?.is_some() {
            return Err(StoreError::StillInstalled);
        }
        fs::create_dir_all(self.module_dir(id))?;
        self.run(id, &Journal::DeleteData, migration)
    }

    /// Finishes or undoes interrupted operations. Safe to repeat. Returns the
    /// modules that are damaged or could not be recovered; the others stay
    /// usable.
    pub fn recover(
        &mut self,
        migration: &mut dyn Migration,
    ) -> Result<Vec<(ModuleId, StoreError)>, StoreError> {
        let mut failed = Vec::new();
        for id in self.module_ids()? {
            let result = self
                .recover_module(&id, migration)
                .and_then(|()| self.read_record::<Active>(&id, "active.json"));
            if let Err(error) = result {
                failed.push((id, error));
            }
        }
        Ok(failed)
    }

    fn step(&self, id: &ModuleId, from: Option<&Installed>, to: &Installed) -> MigrationStep {
        MigrationStep {
            module: id.clone(),
            data_dir: self.data_dir(id),
            from: from.map(|f| (f.version.clone(), f.data_schema_version)),
            to: (to.version.clone(), to.data_schema_version),
        }
    }

    /// Records the intent, then carries it out as recovery would.
    fn run(
        &mut self,
        id: &ModuleId,
        journal: &Journal,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        self.write_record(id, "journal.json", journal)?;
        self.recover_module(id, migration)
    }

    fn recover_module(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let dir = self.module_dir(id);
        let active_path = dir.join("active.json");
        let journal_path = dir.join("journal.json");
        let mut journal = match self.read_record::<Journal>(id, "journal.json") {
            Ok(Some(journal)) => journal,
            Ok(None) => return Ok(()),
            Err(error @ StoreError::Corrupted(_)) => {
                // Nobody knows how far the operation got, so the record cannot
                // be trusted either. Damage it, then drop the journal.
                if active_path.try_exists()? {
                    fsutil::write_atomic(&active_path, b"")?;
                }
                fsutil::remove_file(&journal_path)?;
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        if let Journal::Verified { step, .. }
        | Journal::Confirm { step }
        | Journal::Rollback { step } = &mut journal
        {
            step.module = id.clone();
            step.data_dir = self.data_dir(id);
        }
        let (mut active, damaged) = match self.read_record::<Active>(id, "active.json") {
            Ok(active) => (active, false),
            Err(StoreError::Corrupted(_)) => (None, true),
            Err(error) => return Err(error),
        };
        if damaged && matches!(journal, Journal::Confirm { .. } | Journal::Rollback { .. }) {
            // Leave data and snapshot alone; the module needs a repair.
            fsutil::remove_file(&journal_path)?;
            return Err(StoreError::Corrupted(id.clone()));
        }
        match journal {
            Journal::Staging => {}
            Journal::Verified { step, to } => {
                if active.as_ref().is_none_or(|a| a.current != to) {
                    migration.restore(&step)?;
                    failpoint("abort.restored")?;
                    migration.discard(&step)?;
                    failpoint("abort.discarded")?;
                    remove_unused_data_dir(&step);
                }
            }
            Journal::Confirm { step } => {
                failpoint("confirm.journal")?;
                if let Some(active) = &mut active {
                    active.confirmed = true;
                    active.previous = None;
                    self.write_record(id, "active.json", active)?;
                }
                failpoint("confirm.marked")?;
                migration.discard(&step)?;
                failpoint("confirm.discarded")?;
            }
            Journal::Rollback { step } => {
                failpoint("rollback.journal")?;
                // Unconfirmed means `active.json` is not rewritten yet.
                if let Some(pending) = active.take_if(|a| !a.confirmed) {
                    migration.restore(&step)?;
                    failpoint("rollback.restored")?;
                    active = pending.previous.map(|current| Active {
                        current,
                        previous: None,
                        confirmed: true,
                    });
                    match &active {
                        Some(active) => self.write_record(id, "active.json", active)?,
                        None => fsutil::remove_file(&active_path)?,
                    }
                }
                failpoint("rollback.activated")?;
                migration.discard(&step)?;
                failpoint("rollback.discarded")?;
                remove_unused_data_dir(&step);
            }
            Journal::Uninstall => {
                failpoint("uninstall.journal")?;
                if damaged {
                    self.retain_salvaged(id)?;
                    failpoint("uninstall.retained")?;
                    fsutil::remove_file(&active_path)?;
                } else if let Some(removed) = active.take() {
                    self.write_record(id, "retained.json", &removed.current)?;
                    failpoint("uninstall.retained")?;
                    fsutil::remove_file(&active_path)?;
                }
                failpoint("uninstall.deactivated")?;
            }
            Journal::DeleteData => {
                failpoint("delete.journal")?;
                fsutil::remove_dir(&self.data_dir(id))?;
                failpoint("delete.data")?;
                fsutil::remove_file(&dir.join("retained.json"))?;
            }
        }
        // Re-read: the sweep must follow what is on disk. The versions of a
        // damaged module are all kept, for repair.
        match self.read_record::<Active>(id, "active.json") {
            Ok(active) => self.sweep(id, active.as_ref()),
            Err(StoreError::Corrupted(_)) => {
                let _ = fsutil::remove_dir(&dir.join("staging"));
            }
            Err(error) => return Err(error),
        }
        fsutil::remove_file(&journal_path)?;
        Ok(())
    }

    /// Removes staging and versions that nothing refers to. Best effort: on
    /// Windows a file that is still open cannot be deleted, and the next
    /// operation tries again.
    fn sweep(&self, id: &ModuleId, active: Option<&Active>) {
        let dir = self.module_dir(id);
        let _ = fsutil::remove_dir(&dir.join("staging"));
        let keep: Vec<PathBuf> = active
            .iter()
            .flat_map(|a| std::iter::once(&a.current).chain(&a.previous))
            .map(|installed| self.package_dir(id, installed))
            .collect();
        if let Ok(entries) = fs::read_dir(dir.join("versions")) {
            for path in entries.flatten().map(|e| e.path()) {
                if !keep.contains(&path) {
                    let _ = fsutil::remove_dir(&path);
                }
            }
        }
    }
}

/// Undoing the only version that ever had data leaves no empty folder behind.
/// `remove_dir` refuses a folder that has content.
fn remove_unused_data_dir(step: &MigrationStep) {
    if step.from.is_none() {
        let _ = fs::remove_dir(&step.data_dir);
    }
}

/// Module IDs become directory names, and `con.example` is a device on Windows.
fn check_usable(id: &ModuleId) -> Result<(), StoreError> {
    if is_safe_relative_path(id.as_str()) {
        Ok(())
    } else {
        Err(StoreError::UnusableId(id.clone()))
    }
}

/// Every version a module may come to run: the current one and, until it is
/// confirmed, the one it can be rolled back to.
fn versions(active: &Active) -> impl Iterator<Item = &Installed> {
    std::iter::once(&active.current).chain(&active.previous)
}

fn check_dependents(
    records: &BTreeMap<ModuleId, Active>,
    id: &ModuleId,
    version: &Version,
) -> Result<(), StoreError> {
    let broken = records.iter().find(|(other, record)| {
        *other != id
            && versions(record).any(|v| v.dependencies.get(id).is_some_and(|r| !r.matches(version)))
    });
    match broken {
        Some((other, _)) => Err(StoreError::RequiredBy(other.clone())),
        None => Ok(()),
    }
}

fn check_unused(records: &BTreeMap<ModuleId, Active>, id: &ModuleId) -> Result<(), StoreError> {
    match records.iter().find(|(other, record)| {
        *other != id && versions(record).any(|v| v.dependencies.contains_key(id))
    }) {
        Some((other, _)) => Err(StoreError::RequiredBy(other.clone())),
        None => Ok(()),
    }
}
