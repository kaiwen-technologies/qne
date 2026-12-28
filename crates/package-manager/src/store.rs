//! Installed packages on disk.
//!
//! ```text
//! <root>/lock
//! <root>/modules/<id>/active.json    what runs; replaced atomically
//! <root>/modules/<id>/journal.json   the operation in progress
//! <root>/modules/<id>/retained.json  which version the data belongs to
//! <root>/modules/<id>/snapshots.json  the data snapshots the hook still holds
//! <root>/modules/<id>/versions/<digest prefix>/   never modified
//! <root>/modules/<id>/staging/       scratch
//! <root>/data/<id>/                  module data
//! ```
//!
//! Every operation writes its journal entry first. Writing `active.json` is the
//! commit point of an install: [`PackageStore::recover`] undoes an install that
//! stopped before it and completes every other operation. After a successful
//! recovery a module is entirely in the old or entirely in the new state.
//!
//! Each update gets its own numbered snapshot. A snapshot whose operation was
//! cut off by damaged records is never restored or discarded on its own; it is
//! reported until [`PackageStore::discard_preserved`].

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
/// Raise this with any change to [`Journal`], so that an older app refuses the
/// journal instead of taking it for damage.
const JOURNAL_FORMAT: u64 = 1;
/// Of `deletion.json`.
const DELETION_FORMAT: u64 = 1;

/// The caller's choice about data whose origin nobody knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownData {
    Refuse,
    /// The user accepts that this package takes the data over. Its publisher
    /// and schema cannot be checked; the migration has to.
    Adopt,
}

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

/// Which version wrote a set of module data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DataVersion {
    /// There is no data.
    #[default]
    Absent,
    /// The records that said so were damaged. Nothing is assumed about it.
    Unknown,
    Known {
        version: Version,
        schema: u32,
    },
}

/// What is known about a set of module data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataState {
    /// `None` if there is no data or nobody knows.
    pub publisher: Option<String>,
    pub version: DataVersion,
}

impl DataState {
    fn of(installed: &Installed) -> Self {
        Self {
            publisher: Some(installed.publisher.clone()),
            version: DataVersion::Known {
                version: installed.version.clone(),
                schema: installed.data_schema_version,
            },
        }
    }
}

/// A snapshot of a module's data and what it holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub number: u64,
    pub data: DataState,
    /// The user asked to delete the data this holds. It cannot be restored.
    #[serde(skip)]
    pub delete_requested: bool,
}

/// The user's last request to delete a module's data, in `deletion.json`. It
/// is written before anything is touched and is all there is to resume from:
/// deleting uses no journal. Kept apart from the index, so that losing that
/// does not bring deleted data back.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Deletion {
    /// Numbers are never reused: everything up to this one is covered.
    through: u64,
    state: DeletionState,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum DeletionState {
    /// The data folder may still be there. Nothing is installed meanwhile.
    Requested,
    /// The data folder is gone; the hook may still hold snapshots.
    DataRemoved,
    Complete,
    /// The record was damaged, so nobody knows what was still to be done.
    Unverifiable,
}

/// The active record of a module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Active {
    pub current: Installed,
    /// Kept until `current` is confirmed healthy.
    pub previous: Option<Installed>,
    pub confirmed: bool,
    /// The data snapshot taken before this update.
    snapshot: u64,
    /// What `retained.json` held before this update.
    data_before: DataState,
}

/// The data change that comes with a version change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationStep {
    pub module: ModuleId,
    /// Not written to the journal: it is derived from where the store is now.
    #[serde(skip)]
    pub data_dir: PathBuf,
    /// Which snapshot to take, restore or discard. Never reused while the
    /// snapshot may still exist.
    pub snapshot: u64,
    /// What wrote the existing data, installed or since removed.
    pub from: DataVersion,
    /// What the data is meant for afterwards.
    pub to: DataVersion,
}

/// Changes module data. The process can stop at any instant inside any method,
/// so an implementation must keep these promises:
///
/// - Snapshots are kept apart by `step.snapshot`; no method touches another
///   number's snapshot.
/// - `list` names the complete snapshots of a module, and only those. A
///   snapshot of no data counts too.
/// - `preserve` takes a complete, durable snapshot of the data without
///   changing the data. It can be repeated.
/// - The hook cleans up whatever an interrupted `preserve` or `migrate` left
///   of an incomplete snapshot. `list` does not name it, so the store cannot
///   know of it, and no `discard` or deletion of the store's reaches it.
/// - `migrate` changes nothing before its snapshot of the data is complete and
///   durable.
/// - `restore` puts that snapshot back. It does nothing if there is no such
///   snapshot, and can be repeated after stopping half way. Restoring a
///   snapshot of no data leaves no files of the data behind.
/// - `discard` removes that snapshot and can be repeated.
/// - When `step.from` is `Unknown`, `migrate` establishes the format from the
///   data itself or fails; it must not treat the data as new.
///
/// - `holds_data` says whether there is data outside `step.data_dir`, apart from
///   snapshots. When it does and `step.from` is `Absent`, records were lost, so
///   `migrate` fails.
/// - `erase` removes that data for good, and no snapshot. It can be repeated.
///
/// A snapshot stays until its version is confirmed or rolled back.
pub trait Migration {
    fn holds_data(&mut self, module: &ModuleId) -> io::Result<bool>;
    fn erase(&mut self, module: &ModuleId) -> io::Result<()>;
    fn list(&mut self, module: &ModuleId, data_dir: &Path) -> io::Result<Vec<u64>>;
    fn preserve(&mut self, step: &MigrationStep) -> io::Result<()>;
    fn migrate(&mut self, step: &MigrationStep) -> io::Result<()>;
    fn restore(&mut self, step: &MigrationStep) -> io::Result<()>;
    fn discard(&mut self, step: &MigrationStep) -> io::Result<()>;
}

/// What [`PackageStore::recover`] leaves for the caller to deal with.
#[derive(Debug, Default)]
pub struct Recovery {
    /// Modules that are damaged or could not be recovered.
    pub failed: Vec<(ModuleId, StoreError)>,
    /// Snapshots set aside by a restore, or because damaged records cut off
    /// their operation.
    /// Only the user may decide that one is no longer needed.
    pub preserved: Vec<(ModuleId, u64)>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
enum Journal {
    /// Only staging has been touched.
    Staging,
    /// The package is verified; data and records may be changing.
    Verified {
        step: MigrationStep,
        /// What `active.json` will hold.
        next: Box<Active>,
        /// What `retained.json` holds if this is undone.
        data_before: DataState,
    },
    Confirm {
        step: MigrationStep,
    },
    Rollback {
        step: MigrationStep,
    },
    Uninstall,
    /// Puts a preserved snapshot back, after preserving what it replaces.
    Restore {
        /// Names the snapshot being restored.
        step: MigrationStep,
        source: DataState,
        /// Takes the data being replaced.
        keep: Snapshot,
        kept: bool,
    },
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
    #[error("nobody knows what wrote the existing data; the user has to decide")]
    UnknownData,
    /// Something of the data may be left. It cannot be restored, and `recover`
    /// tries again.
    #[error(
        "{module}: deletion is incomplete; snapshots left: {leftovers:?}, data folder left: {data_remains}"
    )]
    DeletionIncomplete {
        module: ModuleId,
        leftovers: Vec<u64>,
        /// The hook could not list its snapshots, so there may be more.
        unlisted: bool,
        /// The data itself could not be removed. Nothing can be installed
        /// until it is.
        data_remains: bool,
    },
    /// The record of a deletion was damaged. Delete the data again, or say
    /// with [`PackageStore::keep_after_damaged_deletion`] that it may stay.
    #[error("{0}: nobody knows whether a deletion was completed")]
    DeletionUnverifiable(ModuleId),
    #[error("there is no damaged deletion record to resolve")]
    NothingToResolve,
    #[error("the user asked to delete what this snapshot holds")]
    DeletionRequested,
    #[error("there is no unfinished data change to abandon")]
    NothingToAbandon,
    /// A journal or deletion record written by a newer version of the app. It
    /// is left as it is.
    #[error("{0} has records from a newer version of the app")]
    UnsupportedJournal(ModuleId),
    #[error("there is no snapshot with that number")]
    NoSuchSnapshot,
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
        if self.read_journal(id)?.is_some() {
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
                    | StoreError::UnsupportedJournal(_)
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

    fn read_journal(&self, id: &ModuleId) -> Result<Option<Journal>, StoreError> {
        self.read_formatted(id, "journal.json", JOURNAL_FORMAT)
    }

    /// A record that says which format it is in. A newer one is refused, not
    /// taken for damaged and replaced.
    fn read_formatted<T: DeserializeOwned>(
        &self,
        id: &ModuleId,
        name: &str,
        current: u64,
    ) -> Result<Option<T>, StoreError> {
        let Some(mut value) = self.read_record::<serde_json::Value>(id, name)? else {
            return Ok(None);
        };
        let corrupted = || StoreError::Corrupted(id.clone());
        let format = value.as_object_mut().and_then(|o| o.remove("format"));
        match format.and_then(|f| f.as_u64()) {
            Some(format) if format == current => serde_json::from_value(value)
                .map(Some)
                .map_err(|_| corrupted()),
            Some(newer) if newer > current => Err(StoreError::UnsupportedJournal(id.clone())),
            _ => Err(corrupted()),
        }
    }

    fn write_journal(&self, id: &ModuleId, journal: &Journal) -> io::Result<()> {
        self.write_formatted(id, "journal.json", JOURNAL_FORMAT, journal)
    }

    fn write_formatted(
        &self,
        id: &ModuleId,
        name: &str,
        format: u64,
        record: &impl Serialize,
    ) -> io::Result<()> {
        let mut value = serde_json::to_value(record)?;
        value["format"] = format.into();
        self.write_record(id, name, &value)
    }

    fn write_deletion(&self, id: &ModuleId, mark: Deletion) -> io::Result<()> {
        self.write_formatted(id, "deletion.json", DELETION_FORMAT, &mark)
    }

    /// Writes the record, or removes it.
    fn set_record(
        &self,
        id: &ModuleId,
        name: &str,
        value: Option<&impl Serialize>,
    ) -> io::Result<()> {
        match value {
            Some(value) => self.write_record(id, name, value),
            None => fsutil::remove_file(&self.module_dir(id).join(name)),
        }
    }

    /// Copies a damaged record aside before it is replaced. Never overwrites
    /// an earlier copy.
    fn quarantine(&self, id: &ModuleId, name: &str) -> io::Result<()> {
        let dir = self.module_dir(id);
        let mut number = 1;
        let aside = loop {
            let aside = dir.join(format!("{name}.damaged-{number}"));
            if !aside.try_exists()? {
                break aside;
            }
            number += 1;
        };
        fs::copy(dir.join(name), &aside)?;
        File::options().write(true).open(aside)?.sync_all()?;
        failpoint("record.quarantined")
    }

    /// What is known about the data of a module.
    fn data_state(&self, id: &ModuleId) -> Result<DataState, StoreError> {
        match self.read_record(id, "retained.json") {
            Ok(Some(state)) => Ok(state),
            // Data that no record accounts for is nobody's known data.
            Ok(None) if is_empty(&self.data_dir(id))? => Ok(DataState::default()),
            Ok(None) => Ok(DataState {
                publisher: None,
                version: DataVersion::Unknown,
            }),
            Err(StoreError::Corrupted(_)) => {
                let unknown = DataState {
                    publisher: None,
                    version: DataVersion::Unknown,
                };
                self.quarantine(id, "retained.json")?;
                self.write_record(id, "retained.json", &unknown)?;
                Ok(unknown)
            }
            Err(error) => Err(error),
        }
    }

    /// "No data" is recorded too: snapshots may lie in the data folder.
    fn set_data_state(&self, id: &ModuleId, state: &DataState) -> io::Result<()> {
        self.write_record(id, "retained.json", state)
    }

    /// The snapshots the hook still holds. A missing or damaged index is
    /// rebuilt from the snapshots that exist; what they hold is then unknown,
    /// except where the active record proves it.
    fn index(
        &self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<Vec<Snapshot>, StoreError> {
        let damaged = match self.read_record(id, "snapshots.json") {
            Ok(Some(index)) => return Ok(index),
            Ok(None) => false,
            Err(StoreError::Corrupted(_)) => true,
            Err(error) => return Err(error),
        };
        let mut numbers = migration.list(id, &self.data_dir(id))?;
        numbers.sort_unstable();
        let pending = match self.read_record::<Active>(id, "active.json") {
            Ok(active) => active.filter(|a| !a.confirmed),
            Err(StoreError::Corrupted(_)) => None,
            Err(error) => return Err(error),
        };
        // One publisher owns the data of a module until it is deleted.
        let publisher = if numbers.is_empty() {
            None
        } else {
            self.data_state(id)?.publisher
        };
        let index: Vec<Snapshot> = numbers
            .into_iter()
            .map(|number| {
                let data = match &pending {
                    Some(active) if active.snapshot == number => active.data_before.clone(),
                    _ => DataState {
                        publisher: publisher.clone(),
                        version: DataVersion::Unknown,
                    },
                };
                Snapshot {
                    number,
                    data,
                    delete_requested: false,
                }
            })
            .collect();
        if damaged {
            self.quarantine(id, "snapshots.json")?;
        }
        if damaged || !index.is_empty() {
            self.write_record(id, "snapshots.json", &index)?;
        }
        Ok(index)
    }

    /// A number no snapshot of this module has had. The highest one given out
    /// is kept apart from the index, so that a discarded number stays used.
    fn free_number(&self, id: &ModuleId, migration: &mut dyn Migration) -> Result<u64, StoreError> {
        let deleted = self.deletion(id)?.map_or(0, |d| d.through);
        let given = self.given_number(id)?.max(deleted);
        let listed = self.index(id, migration)?.into_iter().map(|s| s.number);
        let existing = migration.list(id, &self.data_dir(id))?;
        let highest = listed.chain(existing).fold(given, u64::max);
        let number = highest
            .checked_add(1)
            .ok_or_else(|| StoreError::Corrupted(id.clone()))?;
        self.write_record(id, "sequence.json", &number)?;
        Ok(number)
    }

    /// No snapshot so far has had a higher number than this.
    fn given_number(&self, id: &ModuleId) -> Result<u64, StoreError> {
        let given = match self.read_record::<u64>(id, "sequence.json") {
            Ok(Some(given)) => given,
            // A module without records has never had a snapshot numbered.
            Ok(None) if !self.has_records(id)? => 0,
            Ok(None) => clock_floor()?,
            Err(StoreError::Corrupted(_)) => {
                self.quarantine(id, "sequence.json")?;
                clock_floor()?
            }
            Err(error) => return Err(error),
        };
        Ok(given)
    }

    /// A damaged record no longer says what it covered or how far it got.
    /// Everything that exists is then refused restoring and reported, and
    /// nothing is discarded on that guess.
    fn deletion(&self, id: &ModuleId) -> Result<Option<Deletion>, StoreError> {
        match self.read_formatted(id, "deletion.json", DELETION_FORMAT) {
            Err(StoreError::Corrupted(_)) => {
                let mark = Deletion {
                    through: clock_floor()?,
                    state: DeletionState::Unverifiable,
                };
                self.quarantine(id, "deletion.json")?;
                self.write_deletion(id, mark)?;
                Ok(Some(mark))
            }
            mark => mark,
        }
    }

    /// Discards every covered snapshot, and returns what the hook kept and
    /// whether it could not list. What it kept stays in the index.
    fn discard_covered(
        &self,
        id: &ModuleId,
        through: u64,
        migration: &mut dyn Migration,
    ) -> Result<(Vec<u64>, bool), StoreError> {
        let listed = migration.list(id, &self.data_dir(id)).ok();
        // With a list, a lost index is rebuilt and nothing drops out of sight.
        // Without one, a damaged index is set aside and rebuilt later.
        let index = match &listed {
            Some(_) => Some(self.index(id, migration)?),
            None => match self.read_record(id, "snapshots.json") {
                Ok(index) => index,
                Err(StoreError::Corrupted(_)) => {
                    self.quarantine(id, "snapshots.json")?;
                    fsutil::remove_file(&self.module_dir(id).join("snapshots.json"))?;
                    None
                }
                Err(error) => return Err(error),
            },
        };
        let unlisted = listed.is_none();
        let indexed = index.iter().flatten().map(|s: &Snapshot| s.number);
        let numbers: BTreeSet<u64> = indexed
            .chain(listed.into_iter().flatten())
            .filter(|n| *n <= through)
            .collect();
        let mut leftovers = Vec::new();
        let mut gone = BTreeSet::new();
        for number in numbers {
            let step = self.step(id, DataVersion::Unknown, DataVersion::Absent, number);
            if migration.discard(&step).is_ok() {
                gone.insert(number);
            } else {
                leftovers.push(number);
            }
        }
        if let Some(mut kept) = index {
            for number in &leftovers {
                if !kept.iter().any(|s| s.number == *number) {
                    kept.push(Snapshot {
                        number: *number,
                        data: DataState {
                            publisher: None,
                            version: DataVersion::Unknown,
                        },
                        delete_requested: true,
                    });
                }
            }
            kept.retain(|s| !gone.contains(&s.number));
            kept.sort_by_key(|s| s.number);
            let value = (!kept.is_empty()).then_some(&kept);
            self.set_record(id, "snapshots.json", value)?;
        }
        Ok((leftovers, unlisted))
    }

    /// Carries a deletion as far as it goes, from wherever it stopped. `Ok`
    /// means that nothing is left.
    fn finish_deletion(
        &self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let Some(mark) = self.deletion(id)? else {
            return Ok(());
        };
        match mark.state {
            DeletionState::Complete => return Ok(()),
            DeletionState::Unverifiable => {
                return Err(StoreError::DeletionUnverifiable(id.clone()));
            }
            DeletionState::Requested | DeletionState::DataRemoved => {}
        }
        let (leftovers, unlisted) = self.discard_covered(id, mark.through, migration)?;
        let mut data_remains = false;
        // Only while `Requested`: afterwards the folder may be a reinstall's.
        if mark.state == DeletionState::Requested {
            failpoint("delete.discarded")?;
            // A removal cut short leaves data that is no longer what the
            // record says. This also keeps a damaged record aside.
            self.forget_data_version(id)?;
            data_remains =
                migration.erase(id).is_err() | fsutil::remove_dir(&self.data_dir(id)).is_err();
            if !data_remains {
                failpoint("delete.data")?;
                fsutil::remove_file(&self.module_dir(id).join("retained.json"))?;
            }
        }
        let clean = leftovers.is_empty() && !unlisted && !data_remains;
        let state = if clean {
            DeletionState::Complete
        } else if data_remains {
            DeletionState::Requested
        } else {
            DeletionState::DataRemoved
        };
        if state != mark.state {
            self.write_deletion(id, Deletion { state, ..mark })?;
        }
        if clean {
            Ok(())
        } else {
            Err(StoreError::DeletionIncomplete {
                module: id.clone(),
                leftovers,
                unlisted,
                data_remains,
            })
        }
    }

    /// Nothing may move into a data folder that is still to be deleted, or
    /// that may be.
    fn refuse_during_deletion(
        &self,
        id: &ModuleId,
        installed: bool,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let Some(mark) = self.deletion(id)? else {
            return Ok(());
        };
        match mark.state {
            DeletionState::Requested => Err(StoreError::DeletionIncomplete {
                module: id.clone(),
                leftovers: Vec::new(),
                unlisted: false,
                data_remains: true,
            }),
            // An installed module's data was created after any deletion.
            DeletionState::Unverifiable if !installed => {
                if !is_empty(&self.data_dir(id))? || migration.holds_data(id)? {
                    return Err(StoreError::DeletionUnverifiable(id.clone()));
                }
                // With no data and no snapshot there is nothing the damaged
                // record can have been about, so what follows is not doubted.
                if (migration.list(id, &self.data_dir(id))).is_ok_and(|held| held.is_empty()) {
                    let state = DeletionState::Complete;
                    self.write_deletion(id, Deletion { state, ..mark })?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The user's answer to [`StoreError::DeletionUnverifiable`] when nothing
    /// is to be deleted: what is there stays and can be restored again. To
    /// delete it instead, call [`Self::delete_data`].
    ///
    /// **This may bring back data the user asked to delete**, since the damaged
    /// record may have been an unfinished deletion. Call it only with the
    /// user's explicit confirmation, after telling them so.
    pub fn keep_after_damaged_deletion(&mut self, id: &ModuleId) -> Result<(), StoreError> {
        check_usable(id)?;
        match self.deletion(id)? {
            Some(mark) if mark.state == DeletionState::Unverifiable => {
                let kept = Deletion {
                    through: 0,
                    state: DeletionState::Complete,
                };
                Ok(self.write_deletion(id, kept)?)
            }
            _ => Err(StoreError::NothingToResolve),
        }
    }

    fn has_records(&self, id: &ModuleId) -> io::Result<bool> {
        let names = [
            "active.json",
            "retained.json",
            "snapshots.json",
            "deletion.json",
        ];
        for name in names {
            if self.module_dir(id).join(name).try_exists()? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn remember(
        &self,
        id: &ModuleId,
        snapshot: Snapshot,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let mut index = self.index(id, migration)?;
        index.retain(|s| s.number != snapshot.number);
        index.push(snapshot);
        self.write_record(id, "snapshots.json", &index)?;
        Ok(())
    }

    /// [`Self::discard_snapshot`] for an operation that is otherwise done. A
    /// hook that cannot discard or list must not hold the module up: the
    /// snapshot stays, and shows as preserved.
    fn release_snapshot(
        &self,
        id: &ModuleId,
        step: &MigrationStep,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        if migration.discard(step).is_err() {
            return Ok(());
        }
        let indexed = self.read_record::<Vec<Snapshot>>(id, "snapshots.json");
        // Rebuilding the index takes a list. Without one, leave it as it is.
        if !matches!(indexed, Ok(Some(_))) && migration.list(id, &step.data_dir).is_err() {
            return Ok(());
        }
        self.forget_snapshot(id, step.snapshot, migration)
    }

    fn forget_snapshot(
        &self,
        id: &ModuleId,
        number: u64,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let mut index = self.index(id, migration)?;
        if index.iter().any(|s| s.number == number) {
            index.retain(|s| s.number != number);
            self.write_record(id, "snapshots.json", &index)?;
        }
        Ok(())
    }

    /// The snapshots that no pending update stands on. Empty while recovery
    /// has not finished, because nothing is settled then.
    pub fn preserved(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<Vec<Snapshot>, StoreError> {
        let pending = match self.active(id) {
            Ok(active) => active.filter(|a| !a.confirmed).map(|a| a.snapshot),
            Err(StoreError::Corrupted(_)) => None,
            Err(StoreError::RecoveryRequired(_)) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        if !self.module_dir(id).try_exists()? {
            return Ok(Vec::new());
        }
        let mut index = self.index(id, migration)?;
        index.retain(|s| Some(s.number) != pending);
        let deleted = self.deletion(id)?.map_or(0, |d| d.through);
        for snapshot in &mut index {
            snapshot.delete_requested = snapshot.number <= deleted;
        }
        Ok(index)
    }

    /// Discards a preserved snapshot. The caller must have the user's explicit
    /// decision; this cannot be undone.
    pub fn discard_preserved(
        &mut self,
        id: &ModuleId,
        snapshot: u64,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        let preserved = self.preserved(id, migration)?;
        let found = preserved.into_iter().find(|s| s.number == snapshot);
        let found = found.ok_or(StoreError::NoSuchSnapshot)?;
        let step = self.step(id, found.data.version.clone(), found.data.version, snapshot);
        migration.discard(&step)?;
        self.forget_snapshot(id, snapshot, migration)
    }

    /// Replaces the data of a module that is not installed with a preserved
    /// snapshot, and returns the number of the snapshot that now holds the
    /// replaced data. The caller must have the user's explicit choice of
    /// `snapshot`, which stays preserved.
    pub fn restore_preserved(
        &mut self,
        id: &ModuleId,
        snapshot: u64,
        migration: &mut dyn Migration,
    ) -> Result<u64, StoreError> {
        // A running version must never find another version's data.
        if self.active(id)?.is_some() {
            return Err(StoreError::StillInstalled);
        }
        let preserved = self.preserved(id, migration)?;
        let found = preserved.into_iter().find(|s| s.number == snapshot);
        // `restore` does nothing for a snapshot that is not there.
        let exists = migration.list(id, &self.data_dir(id))?.contains(&snapshot);
        let Some(found) = found.filter(|_| exists) else {
            return Err(StoreError::NoSuchSnapshot);
        };
        if found.delete_requested {
            return Err(StoreError::DeletionRequested);
        }
        let current = self.data_state(id)?;
        let mut source = found.data;
        source.publisher = source.publisher.or_else(|| current.publisher.clone());
        let keep = Snapshot {
            number: self.free_number(id, migration)?,
            data: current,
            delete_requested: false,
        };
        let number = keep.number;
        let step = self.step(
            id,
            keep.data.version.clone(),
            source.version.clone(),
            snapshot,
        );
        let journal = Journal::Restore {
            step,
            source,
            keep,
            kept: false,
        };
        self.run(id, &journal, migration)?;
        Ok(number)
    }

    /// What wrote the data of every module that has records, for a backup of the data. A module in
    /// the middle of an operation is unknown.
    pub fn data_states(&self) -> Result<BTreeMap<ModuleId, DataState>, StoreError> {
        let mut states = BTreeMap::new();
        for id in self.module_ids()? {
            let state = match self.active(&id) {
                Ok(Some(active)) => DataState::of(&active.current),
                Ok(None) | Err(StoreError::Corrupted(_)) => self.data_state(&id)?,
                Err(StoreError::RecoveryRequired(_)) => DataState {
                    publisher: None,
                    version: DataVersion::Unknown,
                },
                Err(error) => return Err(error),
            };
            states.insert(id, state);
        }
        Ok(states)
    }

    /// Whether [`Self::adopt_restored`] may follow for this data. The data of a module must not be
    /// newer than the installed version. While the present data is `readable`, the user first
    /// decides about every update; otherwise nobody could.
    pub fn check_restored(
        &self,
        restored: &BTreeMap<ModuleId, DataState>,
        readable: bool,
    ) -> Result<(), StoreError> {
        for id in self.module_ids()? {
            let active = match self.active(&id) {
                Ok(active) => active,
                Err(StoreError::Corrupted(_) | StoreError::RecoveryRequired(_)) => None,
                Err(error) => return Err(error),
            };
            self.deletion(&id)?;
            let Some(active) = active else {
                continue;
            };
            if readable && !active.confirmed {
                return Err(StoreError::Unconfirmed);
            }
            let Some(data) = restored.get(&id) else {
                continue;
            };
            let package = active.current.data_schema_version;
            match (&data.publisher, &data.version) {
                (_, DataVersion::Absent) => {}
                (Some(publisher), _) if *publisher != active.current.publisher => {
                    return Err(StoreError::PublisherChanged(publisher.clone()));
                }
                (_, DataVersion::Unknown) => return Err(StoreError::UnknownData),
                (_, DataVersion::Known { schema, .. }) if *schema > package => {
                    let data = *schema;
                    return Err(StoreError::DataSchemaDowngrade { data, package });
                }
                (_, DataVersion::Known { .. }) => {}
            }
        }
        Ok(())
    }

    /// Brings the records in line after all module data was replaced by a backup. `restored` names
    /// every module that has data now; no snapshot is left. An installed version takes its data
    /// over as after an update, and that update can no longer be undone. A module in the middle of
    /// an operation has to be installed again: the operation was about data that is gone. Repeat
    /// this if the process ends before it returns.
    pub fn adopt_restored(
        &mut self,
        restored: &BTreeMap<ModuleId, DataState>,
    ) -> Result<(), StoreError> {
        let mut ids: BTreeSet<ModuleId> = self.module_ids()?.into_iter().collect();
        ids.extend(restored.keys().cloned());
        for id in &ids {
            check_usable(id)?;
            fs::create_dir_all(self.module_dir(id))?;
            if let Some(mark) = self.deletion(id)?
                && mark.state != DeletionState::Complete
            {
                // It was about what is no longer there.
                let state = DeletionState::Complete;
                self.write_deletion(id, Deletion { state, ..mark })?;
            }
            fsutil::remove_file(&self.module_dir(id).join("snapshots.json"))?;
            let (active, interrupted) = match self.active(id) {
                Ok(active) => (active, false),
                Err(StoreError::Corrupted(_)) => (None, false),
                Err(StoreError::RecoveryRequired(_)) => (None, true),
                Err(error) => return Err(error),
            };
            let Some(mut active) = active else {
                self.set_data_state(id, &restored.get(id).cloned().unwrap_or_default())?;
                if interrupted {
                    // As after a damaged journal, which goes last here too.
                    fsutil::write_atomic(&self.module_dir(id).join("active.json"), b"")?;
                    fsutil::remove_file(&self.module_dir(id).join("journal.json"))?;
                }
                continue;
            };
            if !active.confirmed {
                active.confirmed = true;
                active.previous = None;
                active.data_before = DataState::default();
                self.write_record(id, "active.json", &active)?;
                self.sweep(id, Some(&active));
            }
        }
        Ok(())
    }

    fn write_record(&self, id: &ModuleId, name: &str, value: &impl Serialize) -> io::Result<()> {
        let bytes = serde_json::to_vec(value)?;
        fsutil::write_atomic(&self.module_dir(id).join(name), &bytes)
    }

    /// Verifies `package` and makes it the current version, unconfirmed.
    /// `trust` is asked again, so a revocation since `authorize` still counts.
    ///
    /// This is also how a damaged module is repaired, and how an unconfirmed
    /// version that has been revoked is replaced by a newer one. The latter
    /// keeps the rollback target and its snapshot.
    ///
    /// Data of unknown origin is refused; see [`Self::install_with`].
    pub fn install(
        &mut self,
        release: &Authorized,
        trust: &TrustStore,
        package: impl Read,
        now: SystemTime,
        migration: &mut dyn Migration,
    ) -> Result<Installed, StoreError> {
        let refuse = UnknownData::Refuse;
        self.install_with(release, trust, package, now, refuse, migration)
    }

    /// [`Self::install`] with the user's choice about data of unknown origin.
    pub fn install_with(
        &mut self,
        release: &Authorized,
        trust: &TrustStore,
        package: impl Read,
        now: SystemTime,
        unknown: UnknownData,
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
        if let Some(active) = &active {
            if !active.confirmed && trust.revocation(id, &active.current.version).is_none() {
                return Err(StoreError::Unconfirmed);
            }
            if target.cmp_precedence(&active.current.version).is_le() {
                return Err(StoreError::NotNewer {
                    installed: active.current.version.clone(),
                    target: target.clone(),
                });
            }
        }
        let installed = self.module_dir(id).join("active.json").try_exists()?;
        self.refuse_during_deletion(id, installed, migration)?;
        fs::create_dir_all(self.module_dir(id))?;
        if !damaged {
            self.sweep(id, active.as_ref());
        }
        self.write_journal(id, &Journal::Staging)?;
        let result = self.stage_and_activate(release, trust, package, active, unknown, migration);
        // The same path a restart would take. If it fails too, the journal
        // stays and the caller is told to recover.
        self.recover_module(id, migration)?;
        match result {
            Ok(installed) => Ok(installed),
            // A failure after the commit point leaves the new version.
            Err(error) => match self.active(id) {
                Ok(Some(active))
                    if active.current.version == *target
                        && active.current.sha256 == release.release.sha256 =>
                {
                    Ok(active.current)
                }
                _ => Err(error),
            },
        }
    }

    /// Everything up to and including the commit point.
    fn stage_and_activate(
        &self,
        release: &Authorized,
        trust: &TrustStore,
        package: impl Read,
        active: Option<Active>,
        unknown: UnknownData,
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
        // Which version the data belongs to, as recorded when it changed.
        // Extracted folders are no evidence of that.
        let owner = match &active {
            Some(active) => DataState::of(&active.current),
            None => self.data_state(id)?,
        };
        if owner.version == DataVersion::Unknown && unknown == UnknownData::Refuse {
            return Err(StoreError::UnknownData);
        }
        let to = self.check_manifest(release, trust, &manifest, &owner)?;

        let number = self.free_number(id, migration)?;
        let (previous, snapshot, before_update) = match active {
            Some(pending) if !pending.confirmed => {
                (pending.previous, pending.snapshot, pending.data_before)
            }
            Some(active) => (Some(active.current), number, owner.clone()),
            None => (None, number, owner.clone()),
        };
        let next = Active {
            current: to.clone(),
            previous,
            confirmed: false,
            snapshot,
            data_before: before_update,
        };
        let data = DataState::of(&to);
        let step = self.step(id, owner.version.clone(), data.version.clone(), number);
        let journal = Journal::Verified {
            step: step.clone(),
            next: Box::new(next.clone()),
            data_before: owner.clone(),
        };
        self.write_journal(id, &journal)?;
        failpoint("install.verified")?;
        let held = Snapshot {
            number,
            data: owner,
            delete_requested: false,
        };
        self.remember(id, held, migration)?;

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

        self.set_data_state(id, &data)?;
        self.write_record(id, "active.json", &next)?;
        failpoint("install.activated")?;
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
        owner: &DataState,
    ) -> Result<Installed, StoreError> {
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
        // What is unknown cannot be compared; the migration has to look.
        if let Some(publisher) = &owner.publisher
            && *publisher != manifest.publisher
        {
            return Err(StoreError::PublisherChanged(publisher.clone()));
        }
        if let DataVersion::Known { schema, .. } = owner.version
            && schema > manifest.data_schema_version
        {
            return Err(StoreError::DataSchemaDowngrade {
                data: schema,
                package: manifest.data_schema_version,
            });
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

        Ok(Installed::new(manifest, expected.sha256.clone()))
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
        let step = self.step(
            id,
            active.data_before.version,
            DataState::of(&active.current).version,
            active.snapshot,
        );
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
        // `restore` does nothing for a snapshot that is not there.
        let held = migration.list(id, &self.data_dir(id))?;
        if !held.contains(&active.snapshot) {
            return Err(StoreError::NoSuchSnapshot);
        }
        let step = self.step(
            id,
            active.data_before.version,
            DataState::of(&active.current).version,
            active.snapshot,
        );
        self.run(id, &Journal::Rollback { step }, migration)
    }

    /// Fails if another installed module needs this one. For asking before a
    /// change that cannot be taken back, such as [`Self::confirm`].
    pub fn ensure_unused(&self, id: &ModuleId) -> Result<(), StoreError> {
        check_unused(&self.records()?, id)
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
    /// user's explicit confirmation; this cannot be undone. `Ok` means that
    /// nothing is left. Otherwise the request stays recorded and `recover`
    /// goes on with it.
    pub fn delete_data(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        if self.active(id)?.is_some() {
            return Err(StoreError::StillInstalled);
        }
        fs::create_dir_all(self.module_dir(id))?;
        // Every number ever given out, so that what cannot be named is covered.
        let index = match self.read_record::<Vec<Snapshot>>(id, "snapshots.json") {
            Ok(index) => index.unwrap_or_default(),
            Err(StoreError::Corrupted(_)) => Vec::new(),
            Err(error) => return Err(error),
        };
        let listed = migration.list(id, &self.data_dir(id)).unwrap_or_default();
        let through = (index.iter().map(|s| s.number))
            .chain(listed)
            .chain(self.deletion(id)?.map(|d| d.through))
            .fold(self.given_number(id)?, u64::max);
        let mark = Deletion {
            through,
            state: DeletionState::Requested,
        };
        self.write_deletion(id, mark)?;
        failpoint("delete.marked")?;
        self.finish_deletion(id, migration)
    }

    /// The last resort for an unfinished data change whose snapshot cannot be
    /// put back: a restore, a rollback or the undoing of an install. Call it
    /// only after `recover` has failed repeatedly: one passing failure during
    /// its own retry is enough to mark a healthy module damaged. The retry
    /// may also complete a pending confirm, uninstall or delete, and then
    /// returns `NothingToAbandon` (or what is wrong with the deletion).
    ///
    /// Otherwise the data is recorded as unknown and every snapshot stays. A
    /// module that was installed is left damaged, to be uninstalled or
    /// installed over.
    pub fn abandon(
        &mut self,
        id: &ModuleId,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        check_usable(id)?;
        // Refuses a newer app's journal before anything is run.
        self.read_journal(id)?;
        let recovered = self.recover_module(id, migration);
        match recovered.and_then(|()| self.finish_deletion(id, migration)) {
            Ok(()) => return Err(StoreError::NothingToAbandon),
            Err(
                error @ (StoreError::DeletionIncomplete { .. }
                | StoreError::DeletionUnverifiable(_)),
            ) => return Err(error),
            Err(_) => {}
        }
        let journal = self.read_journal(id)?;
        let active = match self.read_record::<Active>(id, "active.json") {
            Ok(active) => active,
            Err(StoreError::Corrupted(_)) => None,
            Err(error) => return Err(error),
        };
        let path = self.module_dir(id).join("active.json");
        let unfinished = match &journal {
            Some(Journal::Restore { kept, .. }) => *kept,
            Some(Journal::Verified { next, .. }) => active.as_ref() != Some(&**next),
            Some(Journal::Rollback { .. }) => match &active {
                Some(active) => !active.confirmed,
                None => path.try_exists()?,
            },
            _ => false,
        };
        if !unfinished {
            return Err(StoreError::NothingToAbandon);
        }
        self.forget_data_version(id)?;
        if path.try_exists()? {
            fsutil::write_atomic(&path, b"")?;
        }
        failpoint("abandon.marked")?;
        fsutil::remove_dir(&self.module_dir(id).join("staging"))?;
        fsutil::remove_file(&self.module_dir(id).join("journal.json"))?;
        Ok(())
    }

    /// Finishes or undoes interrupted operations. Safe to repeat. Damaged and
    /// failed modules are reported; the others stay usable.
    pub fn recover(&mut self, migration: &mut dyn Migration) -> Result<Recovery, StoreError> {
        let mut report = Recovery::default();
        for id in self.module_ids()? {
            let result = self
                .recover_module(&id, migration)
                .and_then(|()| self.finish_deletion(&id, migration))
                .and_then(|()| self.read_record::<Active>(&id, "active.json"));
            if let Err(error) = result {
                let untouchable = matches!(error, StoreError::UnsupportedJournal(_));
                report.failed.push((id.clone(), error));
                if untouchable {
                    continue;
                }
            }
            match self.preserved(&id, migration) {
                Ok(held) => {
                    (report.preserved).extend(held.iter().map(|s| (id.clone(), s.number)));
                }
                Err(error) => report.failed.push((id, error)),
            }
        }
        Ok(report)
    }

    fn step(
        &self,
        id: &ModuleId,
        from: DataVersion,
        to: DataVersion,
        snapshot: u64,
    ) -> MigrationStep {
        MigrationStep {
            module: id.clone(),
            data_dir: self.data_dir(id),
            snapshot,
            from,
            to,
        }
    }

    /// Records the intent, then carries it out as recovery would.
    fn run(
        &mut self,
        id: &ModuleId,
        journal: &Journal,
        migration: &mut dyn Migration,
    ) -> Result<(), StoreError> {
        self.write_journal(id, journal)?;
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
        let mut journal = match self.read_journal(id) {
            Ok(Some(journal)) => journal,
            Ok(None) => return Ok(()),
            Err(error @ StoreError::Corrupted(_)) => {
                // Nobody knows how far the operation got, so the record cannot
                // be trusted either, nor what the data now holds. Damage it,
                // then drop the journal. Its snapshot stays listed and is
                // reported as preserved.
                self.forget_data_version(id)?;
                fsutil::write_atomic(&active_path, b"")?;
                fsutil::remove_file(&journal_path)?;
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        if let Journal::Verified { step, .. }
        | Journal::Confirm { step }
        | Journal::Rollback { step }
        | Journal::Restore { step, .. } = &mut journal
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
            if matches!(journal, Journal::Rollback { .. }) {
                self.forget_data_version(id)?;
            }
            fsutil::remove_file(&journal_path)?;
            return Err(StoreError::Corrupted(id.clone()));
        }
        match journal {
            Journal::Staging => {}
            Journal::Verified {
                step,
                next,
                data_before,
            } => {
                if active.as_ref() == Some(&*next) {
                    // A superseding update keeps the older snapshot instead.
                    if step.snapshot != next.snapshot {
                        self.release_snapshot(id, &step, migration)?;
                    }
                    failpoint("install.cleaned")?;
                } else {
                    migration.restore(&step)?;
                    failpoint("abort.restored")?;
                    self.set_data_state(id, &data_before)?;
                    self.release_snapshot(id, &step, migration)?;
                    failpoint("abort.discarded")?;
                    // The sweep below spares damaged modules, so take back the
                    // folder this install added.
                    let _ = fsutil::remove_dir(&self.package_dir(id, &next.current));
                    remove_unused_data_dir(&step);
                }
            }
            Journal::Confirm { step } => {
                failpoint("confirm.journal")?;
                if let Some(active) = &mut active {
                    active.confirmed = true;
                    active.previous = None;
                    active.data_before = DataState::default();
                    self.write_record(id, "active.json", active)?;
                }
                failpoint("confirm.marked")?;
                // A hook that cannot list also had rollback refused, so this
                // may be the only good copy. Keep it.
                if migration.list(id, &step.data_dir).is_ok() {
                    self.release_snapshot(id, &step, migration)?;
                }
                failpoint("confirm.discarded")?;
            }
            Journal::Rollback { step } => {
                failpoint("rollback.journal")?;
                // Unconfirmed means `active.json` is not rewritten yet.
                if let Some(pending) = active.take_if(|a| !a.confirmed) {
                    migration.restore(&step)?;
                    failpoint("rollback.restored")?;
                    self.set_data_state(id, &pending.data_before)?;
                    active = pending.previous.map(|current| Active {
                        current,
                        previous: None,
                        confirmed: true,
                        snapshot: pending.snapshot,
                        data_before: DataState::default(),
                    });
                    self.set_record(id, "active.json", active.as_ref())?;
                }
                failpoint("rollback.activated")?;
                self.release_snapshot(id, &step, migration)?;
                failpoint("rollback.discarded")?;
                remove_unused_data_dir(&step);
            }
            Journal::Uninstall => {
                failpoint("uninstall.journal")?;
                if damaged {
                    // `retained.json` already says whose data this is.
                    fsutil::remove_file(&active_path)?;
                } else if let Some(removed) = active.take() {
                    self.set_data_state(id, &DataState::of(&removed.current))?;
                    failpoint("uninstall.retained")?;
                    fsutil::remove_file(&active_path)?;
                }
                failpoint("uninstall.deactivated")?;
            }
            Journal::Restore {
                step,
                source,
                keep,
                kept,
            } => {
                failpoint("restore.journal")?;
                fs::create_dir_all(&step.data_dir)?;
                // Once the data has been touched it must not be preserved
                // again: that would overwrite the only copy.
                if !kept {
                    let mut taken = step.clone();
                    taken.snapshot = keep.number;
                    let preserved = (migration.preserve(&taken).map_err(StoreError::from))
                        .and_then(|()| {
                            failpoint("restore.preserved")?;
                            self.remember(id, keep.clone(), migration)
                        });
                    if let Err(error) = preserved {
                        // The data has not been touched, so give the module back.
                        let _ = migration.discard(&taken);
                        failpoint("restore.dropping")?;
                        fsutil::remove_file(&journal_path)?;
                        return Err(error);
                    }
                    let journal = Journal::Restore {
                        step: step.clone(),
                        source: source.clone(),
                        keep,
                        kept: true,
                    };
                    self.write_journal(id, &journal)?;
                }
                failpoint("restore.kept")?;
                migration.restore(&step)?;
                failpoint("restore.restored")?;
                self.set_data_state(id, &source)?;
                failpoint("restore.recorded")?;
            }
        }
        // Re-read: the sweep must follow what is on disk. A damaged module's
        // version folders are left alone.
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

    /// Records that nobody knows any more what the data holds.
    fn forget_data_version(&self, id: &ModuleId) -> Result<(), StoreError> {
        let mut state = self.data_state(id)?;
        if state.version != DataVersion::Absent || self.data_dir(id).try_exists()? {
            state.version = DataVersion::Unknown;
            self.set_data_state(id, &state)?;
        }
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
    if step.from == DataVersion::Absent {
        let _ = fs::remove_dir(&step.data_dir);
    }
}

fn is_empty(dir: &Path) -> io::Result<bool> {
    match fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.next().is_none()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

/// Far above any number that was counted up, or started this way before.
fn clock_floor() -> io::Result<u64> {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    Ok(since.map_err(io::Error::other)?.as_millis() as u64)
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
