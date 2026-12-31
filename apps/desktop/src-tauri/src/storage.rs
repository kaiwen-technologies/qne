//! What modules store, in the encrypted database of the profile (ADR-0013). Without an open
//! profile nothing is stored, rather than somewhere without encryption.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io, mem,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock, RwLockReadGuard, TryLockError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use qne_core::{ModuleId, manifest::Capability};
use qne_jobs::{
    SystemClock,
    worker::{Options, Registry, Workers},
};
use qne_module_data::{Backup, Error, Limits, Origin};
use qne_package_manager::{DataVersion, Migration, MigrationStep};
use qne_storage::{Database, Profile, Schema};
use serde_json::{Value, json};
use tauri::State as Managed;

use crate::{backup, library::Library, modules::Modules};

#[tauri::command]
pub fn profile_status(storage: Managed<'_, Arc<Storage>>) -> Status {
    storage.status()
}

#[tauri::command(async)]
pub fn create_profile(
    storage: Managed<'_, Arc<Storage>>,
    library: Managed<'_, Library>,
    modules: Managed<'_, Modules>,
    passphrase: String,
) -> Result<(), Refusal> {
    library.when_opened(&modules, || storage.create(&passphrase))
}

/// Opens the profile when Windows cannot, for example after its account was set up again.
#[tauri::command(async)]
pub fn recover_profile(
    storage: Managed<'_, Arc<Storage>>,
    library: Managed<'_, Library>,
    modules: Managed<'_, Modules>,
    passphrase: String,
) -> Result<(), Refusal> {
    library.when_opened(&modules, || storage.recover(&passphrase))
}

#[tauri::command(async)]
pub fn change_passphrase(
    storage: Managed<'_, Arc<Storage>>,
    current: String,
    new: String,
) -> Result<(), Refusal> {
    storage.change_passphrase(&current, &new)
}

/// A call of `qne.storage`.
#[derive(Debug, PartialEq)]
pub enum Call {
    Get(Get),
    Page(Page),
    Write(Write),
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Get {
    key: String,
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    prefix: String,
    after: Option<String>,
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Write {
    /// `null` removes the key.
    changes: BTreeMap<String, Option<String>>,
}

/// Decided by the owner (ADR-0004). Counted as Unicode characters.
const MIN_PASSPHRASE: usize = 12;
/// How long finished jobs, events and shown notifications are kept. Decided by the owner (ADR-0012,
/// ADR-0015).
pub const KEEP_FINISHED: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// For jobs that are running when Qne closes. They start again next time.
const GRACE: Duration = Duration::from_secs(2);

#[derive(Default)]
enum State {
    /// There is no profile, so no module has stored anything.
    #[default]
    None,
    /// Windows could not give the key back. The recovery passphrase can open it.
    Locked,
    /// There is one that could not be opened. Like for a locked one, what is in it is unknown.
    Unusable,
    Open {
        profile: Arc<Profile>,
        workers: Workers,
    },
}

/// What the interface has to ask the user for.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    None,
    Locked,
    Unusable,
    Open,
}

/// Why a profile was neither made nor opened. Details go to the log, never a passphrase.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    TooShort,
    Wrong,
    /// The new passphrase counts only after the next start.
    Restart,
    Failed,
}

impl From<qne_storage::Error> for Refusal {
    fn from(error: qne_storage::Error) -> Self {
        if matches!(error, qne_storage::Error::RecoveryFailed) {
            return Self::Wrong;
        }
        eprintln!("profile: {error}");
        Self::Failed
    }
}

#[derive(Default)]
pub struct Storage {
    directory: PathBuf,
    state: RwLock<State>,
    /// Held for reading by every call of a module while it runs.
    calls: RwLock<()>,
    /// What the workers can run. Without it, jobs wait.
    registry: Option<Box<MakeRegistry>>,
}

type MakeRegistry = dyn Fn() -> Registry + Send + Sync;

fn schemas() -> [Schema; 4] {
    [
        qne_module_data::SCHEMA,
        qne_jobs::SCHEMA,
        qne_background::SCHEMA,
        qne_dictation::SCHEMA,
    ]
}

fn replace(
    directory: &Path,
    backup: &Path,
    passphrase: &str,
    check: impl FnOnce(&Backup) -> Result<(), backup::Error>,
) -> Result<(), backup::Error> {
    let staged = Profile::stage_restore(directory, backup, passphrase, &schemas());
    let staged = staged.map_err(|error| match error {
        qne_storage::Error::KeyRejected | qne_storage::Error::IntegrityCheckFailed => {
            backup::Error::Wrong
        }
        error => error.into(),
    })?;
    // Fails for a copy without these tables, which is no backup that Qne made.
    let described = staged.read(description);
    let described = described.map_err(|error| {
        eprintln!("backup: {error}");
        backup::Error::NoBackup
    })?;
    check(&described.ok_or(backup::Error::NoBackup)?)?;
    match staged.activate() {
        // Opening finishes it.
        Err(qne_storage::Error::PublicationPending) => Ok(()),
        result => Ok(result?),
    }
}

fn long_enough(passphrase: &str) -> Result<(), Refusal> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(Refusal::TooShort);
    }
    Ok(())
}

fn opened(profile: Profile, registry: Registry) -> Result<State, qne_storage::Error> {
    // Without this, losing Windows' key would lose the data. If it
    // fails, for example on a full disk, the data can still be used, and the next start tries again.
    let repaired = profile.recovery_intact().and_then(|intact| {
        if intact {
            return Ok(());
        }
        eprintln!("profile: the recovery file was damaged and is written again");
        profile.repair_recovery()
    });
    if let Err(error) = repaired {
        eprintln!("profile: the recovery file could not be checked or written: {error}");
    }
    let purged = loop {
        let database = profile.database();
        match database.write(|tx| qne_background::purge(tx, &SystemClock, KEEP_FINISHED)) {
            Ok(0) => break Ok(()),
            Ok(_) => {}
            Err(error) => break Err(error),
        }
    };
    if let Err(error) = purged {
        eprintln!("profile: old notifications could not be removed: {error}");
    }
    let profile = Arc::new(profile);
    let options = Options {
        // One more than the requests that run at once, so that a module does not miss its own
        // reminders.
        per_module: 3,
        keep: Some(KEEP_FINISHED),
        ..Options::default()
    };
    let workers = Workers::start(profile.clone(), Arc::new(SystemClock), registry, options);
    let workers = workers.map_err(|error| match error {
        qne_jobs::Error::Storage(error) => error,
        error => qne_storage::Error::Io(io::Error::other(error)),
    })?;
    Ok(State::Open { profile, workers })
}

fn load(directory: &Path, registry: Registry) -> State {
    let profile = Profile::open(directory, &schemas());
    match profile.and_then(|profile| opened(profile, registry)) {
        Ok(state) => state,
        Err(qne_storage::Error::NotFound) => State::None,
        Err(qne_storage::Error::OsKeyUnavailable) => State::Locked,
        Err(error) => {
            eprintln!("profile: {error}");
            State::Unusable
        }
    }
}

impl Storage {
    /// Opens the profile in this directory with the key that Windows keeps, if there is one.
    #[cfg(test)]
    pub fn open(directory: PathBuf) -> Self {
        Self::with_work(directory, Registry::default)
    }

    /// The same, and runs these jobs whenever a profile is open.
    pub fn with_work(
        directory: PathBuf,
        registry: impl Fn() -> Registry + Send + Sync + 'static,
    ) -> Self {
        Self {
            state: RwLock::new(load(&directory, registry())),
            directory,
            calls: RwLock::default(),
            registry: Some(Box::new(registry)),
        }
    }

    fn registry(&self) -> Registry {
        self.registry
            .as_ref()
            .map_or_else(Registry::default, |make| make())
    }

    /// After jobs were added, or a module may run again.
    pub fn wake(&self) {
        // Not waited for: whoever replaces the state starts new workers.
        if let Ok(state) = self.state.try_read()
            && let State::Open { workers, .. } = &*state
        {
            workers.wake();
        }
    }

    /// What a call of a module holds while it changes data. None while the profile is about to be
    /// closed or replaced, or a module is about to change.
    pub fn try_call(&self) -> Option<RwLockReadGuard<'_, ()>> {
        match self.calls.try_read() {
            Ok(call) => Some(call),
            Err(TryLockError::Poisoned(call)) => Some(call.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Runs what the module of this opening asked for, if it has these permissions, and wakes the
    /// workers. Blocks.
    pub fn work<T>(
        &self,
        modules: &Modules,
        instance: u64,
        needs: &[Capability],
        operation: impl FnOnce(&Database, ModuleId) -> Result<T, qne_background::Error>,
    ) -> Result<T, &'static str> {
        let _running = self.calls.read().unwrap_or_else(PoisonError::into_inner);
        let module = modules.may(instance, needs).ok_or("denied")?;
        let result = self.with_database(|database| operation(database, module));
        self.wake();
        result
    }

    /// For the interface, which may see the work of all modules.
    pub fn with_database<T>(
        &self,
        operation: impl FnOnce(&Database) -> Result<T, qne_background::Error>,
    ) -> Result<T, &'static str> {
        let profile = self.profile().ok_or("unavailable")?;
        operation(profile.database()).map_err(|error| match error {
            qne_background::Error::Full => "full",
            qne_background::Error::Invalid => "invalid",
            error => {
                eprintln!("background: {error}");
                "failed"
            }
        })
    }

    pub fn status(&self) -> Status {
        match &*self.state.read().unwrap_or_else(PoisonError::into_inner) {
            State::None => Status::None,
            State::Locked => Status::Locked,
            State::Unusable => Status::Unusable,
            State::Open { .. } => Status::Open,
        }
    }

    /// Makes the profile. The passphrase is the only way to the data without this Windows account.
    pub fn create(&self, passphrase: &str) -> Result<(), Refusal> {
        long_enough(passphrase)?;
        self.enter(Status::None, || {
            match Profile::create(&self.directory, passphrase, &schemas()) {
                // It exists, and opening finishes it.
                Err(qne_storage::Error::PublicationPending) => {
                    Profile::open(&self.directory, &schemas())
                }
                result => result,
            }
        })
    }

    pub fn recover(&self, passphrase: &str) -> Result<(), Refusal> {
        self.enter(Status::Locked, || {
            Profile::recover(&self.directory, passphrase, &schemas())
        })
    }

    /// The current one is asked for, so that nobody who finds the computer open can take the way
    /// to the data from its owner.
    pub fn change_passphrase(&self, current: &str, new: &str) -> Result<(), Refusal> {
        long_enough(new)?;
        // Closing and restoring wait until it is done.
        let _call = self.calls.read().unwrap_or_else(PoisonError::into_inner);
        let profile = self.profile().ok_or(Refusal::Failed)?;
        profile
            .change_passphrase(current, new)
            .map_err(|error| match error {
                qne_storage::Error::PublicationPending => {
                    eprintln!("profile: a change of the passphrase waits for the next start");
                    Refusal::Restart
                }
                error => error.into(),
            })
    }

    fn enter(
        &self,
        from: Status,
        open: impl FnOnce() -> Result<Profile, qne_storage::Error>,
    ) -> Result<(), Refusal> {
        // Two calls at once would both try. The second one finds the profile open.
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        match (&*state, from) {
            (State::None, Status::None) | (State::Locked, Status::Locked) => {}
            _ => return Err(Refusal::Failed),
        }
        *state = opened(open()?, self.registry())?;
        Ok(())
    }

    /// Before Qne ends, so that nothing is cut off in the middle.
    pub fn close(&self) {
        let _nobody = self.calls.write().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        if let State::Open { workers, .. } = mem::replace(&mut *state, State::Unusable)
            && !workers.stop(GRACE)
        {
            eprintln!("profile: a job did not end in time");
        }
    }

    /// Writes a backup into a new folder.
    pub fn back_up(
        &self,
        backup: &Path,
        origins: &BTreeMap<ModuleId, Origin>,
    ) -> Result<(), backup::Error> {
        let profile = self.profile().ok_or(backup::Error::Closed)?;
        let made = SystemTime::now().duration_since(UNIX_EPOCH);
        let made = made.map_or(0, |time| time.as_millis() as i64);
        profile.backup_with(backup, |copy| {
            Ok(qne_module_data::describe(copy, made, origins)?)
        })
    }

    /// Replaces the profile, if there is one, with a backup that `check` accepts. What it replaces
    /// stays on the disk. If this fails, the profile is as it was.
    pub fn restore(
        &self,
        backup: &Path,
        passphrase: &str,
        check: impl FnOnce(&Backup) -> Result<(), backup::Error>,
    ) -> Result<(), backup::Error> {
        // No module can read or store anything meanwhile.
        let _nobody = self.calls.write().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        // Only one can have it open, also this process.
        if let State::Open { workers, .. } = mem::replace(&mut *state, State::Unusable)
            && !workers.stop(GRACE)
        {
            eprintln!("backup: a job did not end in time");
        }
        let restored = replace(&self.directory, backup, passphrase, check);
        *state = load(&self.directory, self.registry());
        restored?;
        match &*state {
            State::Open { .. } => Ok(()),
            _ => Err(backup::Error::Restart),
        }
    }

    /// What the profile holds, if it was restored and the modules do not know it yet.
    pub fn restored(&self) -> Result<Option<Backup>, Error> {
        match self.profile() {
            Some(profile) => profile.database().read(description),
            None => Ok(None),
        }
    }

    pub fn forget_restored(&self) -> Result<(), Error> {
        match self.profile() {
            Some(profile) => (profile.database())
                .write(|transaction| qne_module_data::forget_description(transaction)),
            None => Ok(()),
        }
    }

    pub fn profile(&self) -> Option<Arc<Profile>> {
        match &*self.state.read().unwrap_or_else(PoisonError::into_inner) {
            State::Open { profile, .. } => Some(profile.clone()),
            State::None | State::Locked | State::Unusable => None,
        }
    }

    /// None if there certainly is no data. While a profile is not open, nobody may act as if there
    /// were none: undoing an update would then delete what the profile holds.
    fn known(&self) -> io::Result<Option<Arc<Profile>>> {
        match &*self.state.read().unwrap_or_else(PoisonError::into_inner) {
            State::None => Ok(None),
            State::Open { profile, .. } => Ok(Some(profile.clone())),
            State::Locked | State::Unusable => Err(io::Error::other("the profile is not open")),
        }
    }

    /// Answers a call of the module of this opening. Blocks.
    pub fn run(&self, modules: &Modules, instance: u64, call: Call) -> Result<Value, &'static str> {
        let _running = self.calls.read().unwrap_or_else(PoisonError::into_inner);
        // Only now, so that `settle` either waits for this call or makes it end here.
        let module = modules.may_store(instance).ok_or("denied")?;
        let profile = self.profile().ok_or("unavailable")?;
        let database = profile.database();
        let result = match call {
            Call::Get(Get { key }) => database
                .read(|connection| qne_module_data::get(connection, &module, &key))
                .map(|value| json!(value)),
            Call::Page(Page { prefix, after }) => database
                .read(|connection| {
                    qne_module_data::page(connection, &module, &prefix, after.as_deref())
                })
                .map(|page| json!({ "items": page.items, "more": page.more })),
            Call::Write(Write { changes }) => database
                .write(move |transaction| {
                    qne_module_data::write(transaction, &module, &changes, Limits::default())
                })
                .map(|()| Value::Null),
        };
        result.map_err(|error| match error {
            Error::InvalidKey => "invalid",
            Error::Full => "full",
            // Never what the module wrote: the messages of SQLite name tables and columns only.
            error => {
                eprintln!("storage: {error}");
                "failed"
            }
        })
    }

    /// Waits for the calls that have already been allowed.
    pub fn settle(&self) {
        drop(self.calls.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// Bytes of every module that has data, installed or not.
    pub fn sizes(&self) -> BTreeMap<ModuleId, i64> {
        let Some(profile) = self.profile() else {
            return BTreeMap::new();
        };
        let read = |connection: &_| {
            let mut sizes = qne_module_data::stored(connection)?;
            for module in with_work(connection)? {
                sizes.entry(module).or_insert(0);
            }
            Ok::<_, Error>(sizes)
        };
        (profile.database().read(read)).unwrap_or_else(|error| {
            eprintln!("storage: {error}");
            BTreeMap::new()
        })
    }
}

/// Keeps module data safe while the package store changes versions. Changing its format is up to
/// the module itself, when it runs.
///
/// Before there was a profile there was no data, and a snapshot only recorded that, as an empty
/// file. Those still count.
pub struct ModuleData {
    storage: Arc<Storage>,
    markers: PathBuf,
}

impl ModuleData {
    pub fn new(storage: Arc<Storage>, markers: PathBuf) -> Self {
        Self { storage, markers }
    }

    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// After a restore: they stood for snapshots of the data that it replaced.
    pub fn forget_markers(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.markers) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Whether there is nothing that a newly installed module could take over.
    pub fn is_empty(&mut self, module: &ModuleId, data_dir: &Path) -> io::Result<bool> {
        Ok(is_empty(data_dir)? && !self.holds_data(module)?)
    }

    fn change(
        &self,
        module: &ModuleId,
        change: fn(&rusqlite::Transaction<'_>, &ModuleId) -> Result<(), Box<Failed>>,
    ) -> io::Result<()> {
        let Some(profile) = self.storage.known()? else {
            return Ok(());
        };
        let module = module.clone();
        (profile.database())
            .write(move |transaction| change(transaction, &module).map_err(Changed))
            .map_err(|Changed(error)| io::Error::other(error))
    }

    fn marker(&self, step: &MigrationStep) -> PathBuf {
        let folder = self.markers.join(step.module.as_str());
        folder.join(step.snapshot.to_string())
    }

    fn write(
        &self,
        step: &MigrationStep,
        change: fn(&rusqlite::Transaction<'_>, &ModuleId, u64) -> Result<(), Error>,
    ) -> io::Result<()> {
        let Some(profile) = self.storage.known()? else {
            return Ok(());
        };
        let (module, number) = (step.module.clone(), step.snapshot);
        (profile.database())
            .write(move |transaction| change(transaction, &module, number))
            .map_err(io::Error::other)
    }
}

/// Modules whose notifications or requests are in the profile. That counts as data, so that it stays
/// when the module is uninstalled and the user can delete it.
fn with_work(connection: &rusqlite::Connection) -> Result<BTreeSet<ModuleId>, Error> {
    qne_background::modules(connection).map_err(|error| match error {
        qne_background::Error::Sqlite(error) => Error::Sqlite(error),
        error => Error::Storage(qne_storage::Error::Io(io::Error::other(error))),
    })
}

fn description(connection: &rusqlite::Connection) -> Result<Option<Backup>, Error> {
    qne_module_data::description(connection, with_work(connection)?)
}

type Failed = dyn std::error::Error + Send + Sync;

/// Any error of a change that concerns several tables.
struct Changed(Box<Failed>);

impl From<qne_storage::Error> for Changed {
    fn from(error: qne_storage::Error) -> Self {
        Self(error.into())
    }
}

fn is_empty(folder: &Path) -> io::Result<bool> {
    match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        entries => Ok(entries?.next().is_none()),
    }
}

/// Modules have no way to put files there. Should there be some after all, every change is refused
/// rather than made without a real snapshot.
fn refuse_files(step: &MigrationStep) -> io::Result<()> {
    if is_empty(&step.data_dir)? {
        Ok(())
    } else {
        Err(io::Error::other("files of a module cannot be kept safe"))
    }
}

impl Migration for ModuleData {
    fn holds_data(&mut self, module: &ModuleId) -> io::Result<bool> {
        let Some(profile) = self.storage.known()? else {
            return Ok(false);
        };
        let holds = (profile.database()).read(|connection| {
            let items = qne_module_data::usage(connection, module)?.items;
            Ok::<_, Error>(items > 0 || with_work(connection)?.contains(module))
        });
        holds.map_err(io::Error::other)
    }

    fn erase(&mut self, module: &ModuleId) -> io::Result<()> {
        // The copy from before an update of Qne holds the data too.
        if let Some(profile) = self.storage.known()? {
            profile.forget_copy().map_err(io::Error::other)?;
        }
        self.change(module, |tx, module| {
            qne_module_data::erase(tx, module)?;
            Ok(qne_background::erase(tx, module)?)
        })
    }

    fn list(&mut self, module: &ModuleId, _: &Path) -> io::Result<Vec<u64>> {
        let mut found = Vec::new();
        match fs::read_dir(self.markers.join(module.as_str())) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            entries => {
                for entry in entries? {
                    let name = entry?.file_name().into_string();
                    found.extend(name.ok().and_then(|name| name.parse::<u64>().ok()));
                }
            }
        }
        if let Some(profile) = self.storage.known()? {
            let kept = (profile.database())
                .read(|connection| qne_module_data::snapshots(connection, module));
            found.extend(kept.map_err(io::Error::other)?);
        }
        found.sort_unstable();
        found.dedup();
        Ok(found)
    }

    fn preserve(&mut self, step: &MigrationStep) -> io::Result<()> {
        refuse_files(step)?;
        if self.storage.known()?.is_some() {
            return self.write(step, qne_module_data::preserve);
        }
        fs::create_dir_all(self.markers.join(step.module.as_str()))?;
        File::create(self.marker(step))?.sync_all()
    }

    fn migrate(&mut self, step: &MigrationStep) -> io::Result<()> {
        if step.from == DataVersion::Absent && self.holds_data(&step.module)? {
            return Err(io::Error::other("nobody knows what wrote the data"));
        }
        self.preserve(step)
    }

    fn restore(&mut self, step: &MigrationStep) -> io::Result<()> {
        if let Some(profile) = self.storage.known()? {
            let (module, number) = (step.module.clone(), step.snapshot);
            let restored = (profile.database())
                .write(move |transaction| qne_module_data::restore(transaction, &module, number));
            if restored.map_err(io::Error::other)? {
                return Ok(());
            }
        }
        if self.marker(step).try_exists()? {
            refuse_files(step)?;
            self.change(&step.module, |tx, module| {
                Ok(qne_module_data::erase(tx, module)?)
            })?;
        }
        Ok(())
    }

    fn discard(&mut self, step: &MigrationStep) -> io::Result<()> {
        self.write(step, qne_module_data::discard)?;
        match fs::remove_file(self.marker(step)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const ID: &str = "test.one";

    fn module(id: &str) -> ModuleId {
        id.parse().unwrap()
    }

    const PASSPHRASE: &str = "for tests only";

    fn storage(root: &Path) -> Arc<Storage> {
        let storage = Storage::open(root.join("profile"));
        storage.create(PASSPHRASE).unwrap();
        Arc::new(storage)
    }

    fn lose_windows_key(root: &Path) {
        let folders = fs::read_dir(root.join("profile")).unwrap();
        let live = folders
            .map(|entry| entry.unwrap().path())
            .find(|path| path.is_dir())
            .unwrap();
        fs::remove_file(live.join("key.dpapi")).unwrap();
    }

    #[test]
    fn a_profile_needs_twelve_characters_and_then_opens_by_itself() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("profile");
        let new = Storage::open(folder.clone());
        assert_eq!(new.status(), Status::None);
        assert_eq!(new.recover(PASSPHRASE), Err(Refusal::Failed));
        // Eleven characters, but more bytes.
        assert_eq!(new.create("şifreleğiöü"), Err(Refusal::TooShort));
        assert!(!folder.exists());
        assert_eq!(new.create("şifreleğiöüı"), Ok(()));
        assert_eq!(new.status(), Status::Open);
        assert_eq!(new.create(PASSPHRASE), Err(Refusal::Failed));
        new.close();
        assert_eq!(new.status(), Status::Unusable);
        assert_eq!(Storage::open(folder).status(), Status::Open);
    }

    #[test]
    fn without_the_key_of_windows_only_the_passphrase_opens_the_data() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("profile");
        let (_files, modules) = crate::modules::tests::with_storage(&[ID]);
        let instance = modules.open(&module(ID)).unwrap().instance;
        let first = storage(root.path());
        first.run(&modules, instance, set("a", "1")).unwrap();
        first.close();
        lose_windows_key(root.path());

        let locked = Storage::open(folder.clone());
        assert_eq!(locked.status(), Status::Locked);
        assert_eq!(locked.create(PASSPHRASE), Err(Refusal::Failed));
        assert_eq!(locked.recover("something else"), Err(Refusal::Wrong));
        assert_eq!(locked.status(), Status::Locked);
        assert_eq!(locked.recover(PASSPHRASE), Ok(()));
        assert_eq!(locked.run(&modules, instance, get("a")), Ok(json!("1")));
        locked.close();
        assert_eq!(Storage::open(folder).status(), Status::Open);
    }

    #[test]
    fn a_damaged_recovery_file_is_repaired_and_other_damage_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("profile");
        storage(root.path()).close();
        let entries = || fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path());
        let live = entries().find(|path| path.is_dir()).unwrap();
        fs::write(live.join("key.recovery"), "damaged").unwrap();
        Storage::open(folder.clone()).close();
        lose_windows_key(root.path());
        let locked = Storage::open(folder.clone());
        assert_eq!(locked.recover(PASSPHRASE), Ok(()), "it was written again");
        locked.close();

        fs::remove_file(folder.join("CURRENT")).unwrap();
        let unusable = Storage::open(folder.clone());
        assert_eq!(unusable.status(), Status::Unusable);
        assert_eq!(unusable.create(PASSPHRASE), Err(Refusal::Failed));
        assert!(live.join("qne.db").exists());
    }

    #[test]
    fn the_passphrase_changes_only_with_the_current_one() {
        let root = tempfile::tempdir().unwrap();
        let new = "chosen some time later";
        let folder = root.path().join("profile");
        let closed = Storage::open(folder.clone());
        assert_eq!(
            closed.change_passphrase(PASSPHRASE, new),
            Err(Refusal::Failed)
        );
        let storage = storage(root.path());
        let change = |current, new| storage.change_passphrase(current, new);
        assert_eq!(change(PASSPHRASE, "elevenchars"), Err(Refusal::TooShort));
        assert_eq!(change(new, new), Err(Refusal::Wrong));
        change(PASSPHRASE, new).unwrap();
        storage.close();
        lose_windows_key(root.path());
        let locked = Storage::open(folder);
        assert_eq!(locked.recover(PASSPHRASE), Err(Refusal::Wrong));
        locked.recover(new).unwrap();
    }

    fn any(_: &Backup) -> Result<(), backup::Error> {
        Ok(())
    }

    #[test]
    fn a_backup_brings_the_data_back_here_and_on_a_new_computer() {
        let root = tempfile::tempdir().unwrap();
        let (_files, modules) = crate::modules::tests::with_storage(&[ID]);
        let instance = modules.open(&module(ID)).unwrap().instance;
        let here = storage(root.path());
        here.run(&modules, instance, set("a", "before")).unwrap();
        here.profile()
            .unwrap()
            .database()
            .write(|t| qne_module_data::preserve(t, &module(ID), 1))
            .unwrap();
        let origin = Origin {
            publisher: "someone".into(),
            version: "1.0.0".into(),
            data_schema: 2,
        };
        let copy = root.path().join("copy");
        let origins = [(module(ID), origin.clone())].into();
        here.back_up(&copy, &origins).unwrap();
        assert_eq!(here.restored().unwrap(), None, "only the copy says it");
        assert!(here.back_up(&copy, &origins).is_err(), "never overwrites");
        assert!(copy.join("key.recovery").exists());
        here.run(&modules, instance, set("a", "after")).unwrap();

        let value = |storage: &Storage| storage.run(&modules, instance, get("a")).unwrap();
        // Whatever is refused changes nothing, and the profile stays open.
        let wrong = here.restore(&copy, "something else", any);
        assert_eq!(wrong, Err(backup::Error::Wrong));
        let refused = here.restore(&copy, PASSPHRASE, |_| Err(backup::Error::Module));
        assert_eq!(refused, Err(backup::Error::Module));
        assert_eq!(value(&here), json!("after"));

        here.restore(&copy, PASSPHRASE, |found| {
            assert_eq!(found.modules, [(module(ID), Some(origin.clone()))].into());
            Ok(())
        })
        .unwrap();
        assert_eq!(value(&here), json!("before"));
        let sizes = here.sizes();
        assert_eq!(sizes[&module(ID)], 7, "without the copy made for an update");

        let folder = root.path().join("new computer/profile");
        let new = Storage::open(folder.clone());
        assert_eq!(new.status(), Status::None);
        assert_eq!(
            new.restore(&copy, "something else", any),
            Err(backup::Error::Wrong)
        );
        assert_eq!(new.status(), Status::None);
        new.restore(&copy, PASSPHRASE, any).unwrap();
        assert_eq!(value(&new), json!("before"));
        new.close();
        // Until the modules know it, also after a restart.
        let new = Storage::open(folder);
        assert!(new.restored().unwrap().is_some());
        new.forget_restored().unwrap();
        assert_eq!(new.restored().unwrap(), None);
        assert_eq!(value(&new), json!("before"));
    }

    #[test]
    fn a_backup_replaces_a_profile_that_nobody_can_open() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("profile");
        let first = storage(root.path());
        let copy = root.path().join("copy");
        first.back_up(&copy, &BTreeMap::new()).unwrap();
        first.close();
        lose_windows_key(root.path());
        let locked = Storage::open(folder.clone());
        assert_eq!(
            locked.back_up(&root.path().join("other"), &BTreeMap::new()),
            Err(backup::Error::Closed)
        );
        locked.restore(&copy, PASSPHRASE, any).unwrap();
        locked.close();
        fs::write(folder.join("CURRENT"), "damaged").unwrap();
        let unusable = Storage::open(folder.clone());
        assert_eq!(unusable.status(), Status::Unusable);
        fs::write(copy.join("qne.db"), "damaged").unwrap();
        assert_eq!(
            unusable.restore(&copy, PASSPHRASE, any),
            Err(backup::Error::Wrong)
        );
        // The parts of a backup, but nothing says what wrote the data.
        let bare = root.path().join("bare");
        let other = Profile::create(&root.path().join("other"), PASSPHRASE, &schemas()).unwrap();
        other.backup(&bare).unwrap();
        assert_eq!(
            unusable.restore(&bare, PASSPHRASE, any),
            Err(backup::Error::NoBackup)
        );
        assert_eq!(unusable.status(), Status::Unusable);
    }

    fn set(key: &str, value: &str) -> Call {
        let changes = BTreeMap::from([(key.to_owned(), Some(value.to_owned()))]);
        Call::Write(Write { changes })
    }

    fn get(key: &str) -> Call {
        Call::Get(Get { key: key.into() })
    }

    fn step(root: &Path, snapshot: u64, from: DataVersion) -> MigrationStep {
        MigrationStep {
            module: module(ID),
            data_dir: root.join("data"),
            snapshot,
            from,
            to: DataVersion::Absent,
        }
    }

    #[test]
    fn a_module_reaches_only_its_own_data_and_only_with_the_permission() {
        let root = tempfile::tempdir().unwrap();
        let storage = storage(root.path());
        let ids = [ID, "test.two"];
        let (_files, modules) = crate::modules::tests::with_storage(&ids);
        let (_others, without) = crate::modules::tests::with_network(&[ID], "a.com");
        let [one, two] = ids.map(|id| modules.open(&module(id)).unwrap().instance);

        assert_eq!(storage.run(&modules, one, set("a", "1")), Ok(Value::Null));
        assert_eq!(storage.run(&modules, one, get("a")), Ok(json!("1")));
        assert_eq!(storage.run(&modules, two, get("a")), Ok(Value::Null));
        assert_eq!(storage.run(&modules, 99, get("a")), Err("denied"));
        let other = without.open(&module(ID)).unwrap().instance;
        assert_eq!(storage.run(&without, other, get("a")), Err("denied"));
        assert_eq!(storage.run(&modules, one, get("a b")), Err("invalid"));

        let locked = Storage::default();
        assert_eq!(locked.run(&modules, one, get("a")), Err("unavailable"));
        assert_eq!(locked.run(&modules, 99, get("a")), Err("denied"));
    }

    #[test]
    fn what_was_sent_before_closing_is_stored_but_never_into_a_new_version() {
        let root = tempfile::tempdir().unwrap();
        let storage = storage(root.path());
        let (_files, modules) = crate::modules::tests::with_storage(&[ID]);
        let first = modules.open(&module(ID)).unwrap().instance;
        modules.close(first);
        assert_eq!(storage.run(&modules, first, set("a", "1")), Ok(Value::Null));

        // What the library does around every change of a module.
        let package = modules.packages().remove(&module(ID)).unwrap();
        assert_eq!(storage.run(&modules, first, set("a", "2")), Err("denied"));
        modules.forget_closed(&module(ID));
        storage.settle();
        modules.packages().insert(module(ID), package);
        assert_eq!(storage.run(&modules, first, set("a", "2")), Err("denied"));
        let second = modules.open(&module(ID)).unwrap().instance;
        assert_eq!(storage.run(&modules, second, get("a")), Ok(json!("1")));
    }

    #[test]
    fn work_counts_as_data_and_only_deleting_that_removes_it() {
        let root = tempfile::tempdir().unwrap();
        let storage = storage(root.path());
        let note = qne_background::NewNotification {
            key: None,
            title: "a".into(),
            body: String::new(),
            at: Some(i64::MAX),
        };
        (storage.profile().unwrap().database())
            .write(move |tx| qne_background::notify(tx, &SystemClock, &module(ID), &note))
            .unwrap();
        let mut hook = ModuleData::new(storage.clone(), root.path().join("snapshots"));
        let holds = |hook: &mut ModuleData| hook.holds_data(&module(ID)).unwrap();
        assert!(holds(&mut hook));
        assert_eq!(storage.sizes(), [(module(ID), 0)].into());

        // An update that is undone to a time before there was a profile.
        let update = step(root.path(), 1, DataVersion::Absent);
        fs::create_dir_all(hook.markers.join(ID)).unwrap();
        fs::write(hook.marker(&update), "").unwrap();
        hook.restore(&update).unwrap();
        assert!(holds(&mut hook));

        // A backup says whose it is.
        let origin = Origin {
            publisher: "someone".into(),
            version: "1.0.0".into(),
            data_schema: 1,
        };
        let copy = root.path().join("copy");
        let origins = [(module(ID), origin.clone())].into();
        storage.back_up(&copy, &origins).unwrap();
        let mut found = None;
        let look = |backup: &Backup| {
            found = Some(backup.modules.clone());
            Ok(())
        };
        storage.restore(&copy, PASSPHRASE, look).unwrap();
        assert_eq!(found.unwrap(), [(module(ID), Some(origin))].into());

        // As if an update of Qne had changed the profile.
        let before = root.path().join("profile/before-update");
        fs::create_dir(&before).unwrap();
        hook.erase(&module(ID)).unwrap();
        assert!(!holds(&mut hook) && storage.sizes().is_empty());
        assert!(!before.exists(), "it holds the data too");
    }

    #[test]
    fn settling_waits_for_a_call_that_is_running() {
        let storage = Storage::default();
        let running = storage.calls.read().unwrap();
        std::thread::scope(|scope| {
            let settled = scope.spawn(|| storage.settle());
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(!settled.is_finished());
            drop(running);
            settled.join().unwrap();
        });
    }

    #[test]
    fn an_update_that_is_undone_brings_the_data_back() {
        let root = tempfile::tempdir().unwrap();
        let storage = storage(root.path());
        let (_files, modules) = crate::modules::tests::with_storage(&[ID]);
        let instance = modules.open(&module(ID)).unwrap().instance;
        let mut hook = ModuleData::new(storage.clone(), root.path().join("snapshots"));
        let known = DataVersion::Known {
            version: "1.0.0".parse().unwrap(),
            schema: 1,
        };
        let first = step(root.path(), 1, DataVersion::Absent);
        hook.migrate(&first).unwrap();
        storage.run(&modules, instance, set("a", "old")).unwrap();
        let update = step(root.path(), 2, known);
        hook.migrate(&update).unwrap();
        storage.run(&modules, instance, set("a", "new")).unwrap();
        assert_eq!(hook.list(&module(ID), &update.data_dir).unwrap(), [1, 2]);
        hook.restore(&update).unwrap();
        assert_eq!(storage.run(&modules, instance, get("a")), Ok(json!("old")));

        // Data that no record accounts for is not handed to whoever comes.
        assert!(
            hook.migrate(&step(root.path(), 3, DataVersion::Absent))
                .is_err()
        );
        assert!(!hook.is_empty(&module(ID), &update.data_dir).unwrap());

        hook.erase(&module(ID)).unwrap();
        hook.discard(&first).unwrap();
        hook.discard(&update).unwrap();
        assert!(hook.is_empty(&module(ID), &update.data_dir).unwrap());
        assert!(storage.sizes().is_empty());
        assert!(hook.list(&module(ID), &update.data_dir).unwrap().is_empty());
    }

    /// A module that was installed before there was a profile, and updated after it.
    #[test]
    fn a_snapshot_from_before_the_profile_still_means_no_data() {
        let root = tempfile::tempdir().unwrap();
        let markers = root.path().join("snapshots");
        let before = step(root.path(), 1, DataVersion::Absent);
        let mut hook = ModuleData::new(Arc::default(), markers.clone());
        hook.migrate(&before).unwrap();
        hook.restore(&before).unwrap();

        let storage = storage(root.path());
        let (_files, modules) = crate::modules::tests::with_storage(&[ID]);
        let instance = modules.open(&module(ID)).unwrap().instance;
        storage.run(&modules, instance, set("a", "1")).unwrap();
        let mut hook = ModuleData::new(storage.clone(), markers);
        assert_eq!(hook.list(&module(ID), &before.data_dir).unwrap(), [1]);
        hook.restore(&before).unwrap();
        assert!(!hook.holds_data(&module(ID)).unwrap());
        hook.discard(&before).unwrap();
        hook.discard(&before).unwrap();
        // Without a snapshot there is nothing to put back.
        storage.run(&modules, instance, set("a", "1")).unwrap();
        hook.restore(&before).unwrap();
        assert!(hook.holds_data(&module(ID)).unwrap());
    }

    #[test]
    fn while_the_profile_is_locked_no_data_is_taken_for_missing() {
        let root = tempfile::tempdir().unwrap();
        let markers = root.path().join("snapshots");
        let empty = Storage::open(root.path().join("profile"));
        assert!(
            !ModuleData::new(Arc::new(empty), markers.clone())
                .holds_data(&module(ID))
                .unwrap()
        );

        drop(storage(root.path()));
        lose_windows_key(root.path());
        let locked = Arc::new(Storage::open(root.path().join("profile")));
        let (_files, modules) = crate::modules::tests::with_storage(&[ID]);
        let instance = modules.open(&module(ID)).unwrap().instance;
        assert_eq!(locked.run(&modules, instance, get("a")), Err("unavailable"));
        let mut hook = ModuleData::new(locked, markers.clone());
        let step = step(root.path(), 1, DataVersion::Absent);
        assert!(hook.holds_data(&step.module).is_err());
        assert!(hook.erase(&step.module).is_err());
        assert!(hook.list(&step.module, &step.data_dir).is_err());
        assert!(hook.preserve(&step).is_err());
        assert!(hook.migrate(&step).is_err());
        assert!(hook.restore(&step).is_err());
        assert!(hook.discard(&step).is_err());
        assert!(!markers.exists());
    }

    #[test]
    fn files_in_the_data_folder_stop_every_change() {
        let root = tempfile::tempdir().unwrap();
        let mut hook = ModuleData::new(storage(root.path()), root.path().join("snapshots"));
        let step = step(root.path(), 7, DataVersion::Absent);
        fs::create_dir(&step.data_dir).unwrap();
        fs::write(step.data_dir.join("notes"), "x").unwrap();
        assert!(hook.migrate(&step).is_err());
        assert!(hook.preserve(&step).is_err());
        assert!(!hook.is_empty(&module(ID), &step.data_dir).unwrap());
        assert!(step.data_dir.join("notes").exists());
    }
}
