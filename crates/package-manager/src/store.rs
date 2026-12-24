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
    manifest::{Manifest, ManifestError, PermissionRequest, Runtime, is_safe_relative_path},
};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::{
    ArchiveError, Authorized, Limits, archive,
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
    #[error("the authorization has expired")]
    AuthorizationExpired,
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
        if self.module_dir(id).join("journal.json").try_exists()? {
            return Err(StoreError::RecoveryRequired(id.clone()));
        }
        self.read_record(id, "active.json")
    }

    /// Every installed module's current version, whether or not it is pending
    /// recovery. For dependency planning, not for loading code.
    pub fn installed(&self) -> Result<BTreeMap<ModuleId, Installed>, StoreError> {
        let mut out = BTreeMap::new();
        for id in self.module_ids()? {
            if let Some(active) = self.read_record::<Active>(&id, "active.json")? {
                out.insert(id, active.current);
            }
        }
        Ok(out)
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
        fsutil::read_optional(&path, MAX_RECORD_BYTES)?
            .map(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e).into())
            })
            .transpose()
    }

    fn write_record(&self, id: &ModuleId, name: &str, value: &impl Serialize) -> io::Result<()> {
        let bytes = serde_json::to_vec(value)?;
        fsutil::write_atomic(&self.module_dir(id).join(name), &bytes)
    }

    /// Verifies `package` and makes it the current version, unconfirmed.
    pub fn install(
        &mut self,
        release: &Authorized,
        package: impl Read,
        now: SystemTime,
        migration: &mut dyn Migration,
    ) -> Result<Installed, StoreError> {
        let id = &release.module;
        check_usable(id)?;
        if release.expires_at.is_reached(now) {
            return Err(StoreError::AuthorizationExpired);
        }
        let target = &release.release.version;
        let active = self.active(id)?;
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
        self.sweep(id, active.as_ref());
        self.write_record(id, "journal.json", &Journal::Staging)?;
        let result = self.stage_and_activate(release, package, from, migration);
        match result {
            Ok(installed) => Ok(installed),
            Err(error) => {
                // The same path a restart would take. If it fails too, the
                // journal stays and the caller is told to recover.
                self.recover_module(id, migration)?;
                // A failure after the commit point leaves the new version.
                match self.active(id)? {
                    Some(active) if active.current.sha256 == release.release.sha256 => {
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
        let (to, owner) = self.check_manifest(release, &manifest, from.as_ref())?;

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

        for (dependency, range) in &manifest.dependencies {
            // `active` refuses a dependency whose own state is still unsettled.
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
        let installed = self.installed()?;
        check_dependents(&installed, id, &manifest.version)?;
        let mut pending: Vec<&ModuleId> = manifest.dependencies.keys().collect();
        let mut seen = BTreeSet::new();
        while let Some(next) = pending.pop() {
            if next == id {
                return Err(StoreError::Cycle(id.clone()));
            }
            if seen.insert(next)
                && let Some(record) = installed.get(next)
            {
                pending.extend(record.dependencies.keys());
            }
        }

        let to = Installed {
            version: manifest.version,
            sha256: expected.sha256.clone(),
            publisher: manifest.publisher,
            data_schema_version: manifest.data_schema_version,
            dependencies: manifest.dependencies,
            permissions: manifest.permissions,
        };
        Ok((to, owner))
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
    /// Data written since the update is lost with it.
    pub fn rollback(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let active = self.active(id)?.ok_or(StoreError::NotInstalled)?;
        if active.confirmed {
            return Err(StoreError::NothingPending);
        }
        let installed = self.installed()?;
        match &active.previous {
            Some(previous) => check_dependents(&installed, id, &previous.version)?,
            None => check_unused(&installed, id)?,
        }
        let owner = match &active.previous {
            Some(previous) => Some(previous.clone()),
            None => self.read_record(id, "retained.json")?,
        };
        let step = self.step(id, owner.as_ref(), &active.current);
        self.run(id, &Journal::Rollback { step }, migration)
    }

    /// Removes the package. Data stays.
    pub fn uninstall(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let active = self.active(id)?.ok_or(StoreError::NotInstalled)?;
        if !active.confirmed {
            return Err(StoreError::Unconfirmed);
        }
        check_unused(&self.installed()?, id)?;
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
    /// modules that could not be recovered; the others stay usable.
    pub fn recover(
        &mut self,
        migration: &mut dyn Migration,
    ) -> Result<Vec<(ModuleId, StoreError)>, StoreError> {
        let mut failed = Vec::new();
        for id in self.module_ids()? {
            if let Err(error) = self.recover_module(&id, migration) {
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
        let Some(mut journal) = self.read_record::<Journal>(id, "journal.json")? else {
            return Ok(());
        };
        if let Journal::Verified { step, .. }
        | Journal::Confirm { step }
        | Journal::Rollback { step } = &mut journal
        {
            step.module = id.clone();
            step.data_dir = self.data_dir(id);
        }
        let dir = self.module_dir(id);
        let active_path = dir.join("active.json");
        let mut active = self.read_record::<Active>(id, "active.json")?;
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
                if let Some(removed) = active.take() {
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
        // Re-read: the sweep must follow what is on disk.
        let active = self.read_record::<Active>(id, "active.json")?;
        self.sweep(id, active.as_ref());
        fsutil::remove_file(&dir.join("journal.json"))?;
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

fn check_dependents(
    installed: &BTreeMap<ModuleId, Installed>,
    id: &ModuleId,
    version: &Version,
) -> Result<(), StoreError> {
    let broken = installed.iter().find(|(other, record)| {
        *other != id
            && record
                .dependencies
                .get(id)
                .is_some_and(|r| !r.matches(version))
    });
    match broken {
        Some((other, _)) => Err(StoreError::RequiredBy(other.clone())),
        None => Ok(()),
    }
}

fn check_unused(
    installed: &BTreeMap<ModuleId, Installed>,
    id: &ModuleId,
) -> Result<(), StoreError> {
    match installed
        .iter()
        .find(|(other, r)| *other != id && r.dependencies.contains_key(id))
    {
        Some((other, _)) => Err(StoreError::RequiredBy(other.clone())),
        None => Ok(()),
    }
}
