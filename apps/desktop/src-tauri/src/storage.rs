//! What modules store, in the encrypted database of the profile (ADR-0013). Without an open
//! profile nothing is stored, rather than somewhere without encryption.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

use qne_core::ModuleId;
use qne_module_data::{Error, Limits};
use qne_package_manager::{DataVersion, Migration, MigrationStep};
use qne_storage::{Database, Profile};
use serde_json::{Value, json};

use crate::modules::Modules;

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

#[derive(Default)]
enum State {
    /// There is no profile, so no module has stored anything.
    #[default]
    None,
    /// There is one that is not open. What modules have stored in it is unknown.
    Locked,
    #[cfg_attr(
        not(feature = "dev-modules"),
        allow(
            dead_code,
            reason = "no release opens a profile before the passphrase rule"
        )
    )]
    Open(Profile),
}

#[derive(Default)]
pub struct Storage {
    state: State,
    /// Held for reading by every call of a module while it runs.
    calls: RwLock<()>,
}

impl Storage {
    #[cfg_attr(
        not(feature = "dev-modules"),
        allow(
            dead_code,
            reason = "no release opens a profile before the passphrase rule"
        )
    )]
    pub fn new(profile: Profile) -> Self {
        Self {
            state: State::Open(profile),
            calls: RwLock::default(),
        }
    }

    /// Without opening the profile that may be in this directory.
    pub fn closed(directory: &Path) -> io::Result<Self> {
        let state = if is_empty(directory)? {
            State::None
        } else {
            State::Locked
        };
        Ok(Self {
            state,
            ..Self::default()
        })
    }

    fn database(&self) -> Option<&Database> {
        match &self.state {
            State::Open(profile) => Some(profile.database()),
            State::None | State::Locked => None,
        }
    }

    /// None if there certainly is no data. While a profile is locked, nobody may act as if there
    /// were none: undoing an update would then delete what the profile holds.
    fn known(&self) -> io::Result<Option<&Database>> {
        match &self.state {
            State::Locked => Err(io::Error::other("the profile is locked")),
            State::None | State::Open(_) => Ok(self.database()),
        }
    }

    /// Answers a call of the module of this opening. Blocks.
    pub fn run(&self, modules: &Modules, instance: u64, call: Call) -> Result<Value, &'static str> {
        let _running = self.calls.read().unwrap_or_else(PoisonError::into_inner);
        // Only now, so that `settle` either waits for this call or makes it end here.
        let module = modules.may_store(instance).ok_or("denied")?;
        let database = self.database().ok_or("unavailable")?;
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
        let Some(database) = self.database() else {
            return BTreeMap::new();
        };
        (database.read(qne_module_data::stored)).unwrap_or_else(|error| {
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

    /// Whether there is nothing that a newly installed module could take over.
    pub fn is_empty(&mut self, module: &ModuleId, data_dir: &Path) -> io::Result<bool> {
        Ok(is_empty(data_dir)? && !self.holds_data(module)?)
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
        let Some(database) = self.storage.known()? else {
            return Ok(());
        };
        let (module, number) = (step.module.clone(), step.snapshot);
        database
            .write(move |transaction| change(transaction, &module, number))
            .map_err(io::Error::other)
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
        let Some(database) = self.storage.known()? else {
            return Ok(false);
        };
        let usage = database.read(|connection| qne_module_data::usage(connection, module));
        Ok(usage.map_err(io::Error::other)?.items > 0)
    }

    fn erase(&mut self, module: &ModuleId) -> io::Result<()> {
        let Some(database) = self.storage.known()? else {
            return Ok(());
        };
        let module = module.clone();
        database
            .write(move |transaction| qne_module_data::erase(transaction, &module))
            .map_err(io::Error::other)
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
        if let Some(database) = self.storage.known()? {
            let kept = database.read(|connection| qne_module_data::snapshots(connection, module));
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
        if let Some(database) = self.storage.known()? {
            let (module, number) = (step.module.clone(), step.snapshot);
            let restored = database
                .write(move |transaction| qne_module_data::restore(transaction, &module, number));
            if restored.map_err(io::Error::other)? {
                return Ok(());
            }
        }
        if self.marker(step).try_exists()? {
            refuse_files(step)?;
            self.erase(&step.module)?;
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

    fn storage(root: &Path) -> Arc<Storage> {
        let schemas = [qne_module_data::SCHEMA];
        let profile = Profile::create(&root.join("profile"), "for tests", &schemas).unwrap();
        Arc::new(Storage::new(profile))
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
        let empty = Storage::closed(&root.path().join("profile")).unwrap();
        assert!(
            !ModuleData::new(Arc::new(empty), markers.clone())
                .holds_data(&module(ID))
                .unwrap()
        );

        drop(storage(root.path()));
        let locked = Arc::new(Storage::closed(&root.path().join("profile")).unwrap());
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
