//! Installs, updates and removes modules from the signed package store (ADR-0003, ADR-0006), and
//! decides which of them may run.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

use qne_core::{
    ModuleId,
    manifest::{Capability, PermissionRequest, Platform},
    module_state::Health,
};
use qne_package_manager::{
    Active, Authorized, DataState, Environment, Installed, Limits, MAX_CATALOG_BYTES,
    MAX_ROOT_BYTES, PackageStore, Release, StoreError, Timestamp, TrustError, TrustStore,
    UnknownData, permission_diff,
};
use reqwest::Url;
use tauri::State;

use crate::{
    backup::states,
    choices::{Choices, ENABLED},
    download::{Downloads, Failure, Small},
    modules::{Modules, Package},
    storage::{ModuleData, Storage},
};

/// Where packages come from, and the root that vouches for them.
pub struct Registry {
    pub root: Vec<u8>,
    pub source: Source,
}

/// Nothing from either is trusted.
#[derive(Clone)]
#[cfg_attr(
    not(feature = "dev-modules"),
    expect(dead_code, reason = "there is no registry before the root key exists")
)]
pub enum Source {
    /// Holds `catalog.dsse.json` and `<module>-<version>.wmod`.
    Folder(PathBuf),
    /// Holds `catalog.dsse.json`, and `<version>.root.dsse.json` for every root after the first.
    /// The catalog says where the packages are. Ends in a slash.
    Web(Url),
}

const CATALOG: &str = "catalog.dsse.json";
/// Root updates in one check. More follow with the next.
const MAX_ROOTS: u64 = 8;

/// Installed modules. Every command that changes one runs alone.
pub struct Library(Result<Mutex<Option<Store>>, Error>);

pub struct Store {
    trust: TrustStore,
    packages: PackageStore,
    source: Source,
    /// Packages that are being loaded, named by their digest, and the tag of the catalog.
    downloads: PathBuf,
    data: ModuleData,
    /// Where the user's choices are kept.
    directory: PathBuf,
    enabled: Choices,
    hidden: BTreeSet<ModuleId>,
    /// Language to display name, of every module that could run if it were enabled.
    names: BTreeMap<ModuleId, BTreeMap<String, String>>,
}

const HIDDEN: &str = "modules-hidden.json";

/// What the interface can tell the user. Details go to the log.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Error {
    /// The module has to be closed first.
    Open,
    /// Another installed module needs it.
    Required,
    /// The package or the catalog did not pass verification.
    Rejected,
    /// An update that cannot run is installed and cannot be undone.
    Stuck,
    /// The internet, or the server.
    Unreachable,
    /// The user stopped the download.
    Cancelled,
    Failed,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    NotInstalled,
    Ready,
    /// The user does not let it run.
    Disabled,
    /// Installed, but must not run.
    Damaged,
    Revoked,
    MissingDependency,
}

#[derive(serde::Serialize)]
pub struct Overview {
    /// Whether there is a store, so that modules can be changed at all.
    store: bool,
    /// When the module list was made. None if there is none yet.
    catalog: Option<ListAge>,
    modules: Vec<Listed>,
}

#[derive(serde::Serialize)]
struct ListAge {
    generated: Timestamp,
    /// Too old to install from.
    expired: bool,
}

#[derive(serde::Serialize)]
pub struct Listed {
    id: ModuleId,
    names: BTreeMap<String, String>,
    /// From the catalog, unlike the names, which the module chose.
    publisher: Option<String>,
    status: Status,
    /// Whether the user lets it run. It may still be damaged, for example.
    enabled: bool,
    /// Whether the user does not want to see it. It works all the same.
    hidden: bool,
    version: Option<String>,
    /// Whether the user still has to keep or undo an update.
    undoable: bool,
    offer: Option<Offer>,
    /// Whether it may use the network. None if it does not ask for it or cannot run.
    network: Option<bool>,
    /// Bytes it has stored, with the copies made before updates. None if there is nothing.
    data: Option<i64>,
}

/// A version that can be installed now.
#[derive(serde::Serialize)]
struct Offer {
    version: String,
    /// Bytes to load.
    size: u64,
    /// What it asks for that the installed version did not.
    permissions: BTreeSet<(Capability, Option<String>)>,
}

#[tauri::command(async)]
pub fn list_modules(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
) -> Result<Overview, Error> {
    library.list(&modules)
}

/// Only the user starts this, so Qne connects to nothing by itself.
#[tauri::command]
pub async fn check_updates(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    downloads: State<'_, Downloads>,
) -> Result<(), Error> {
    library.refresh(&modules, &downloads).await
}

/// Installs the newest version, or updates to it.
#[tauri::command]
pub async fn install_module(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    downloads: State<'_, Downloads>,
    id: ModuleId,
    version: String,
) -> Result<(), Error> {
    library.install(&modules, &downloads, &id, &version).await
}

/// Keeps an update for good. Only the user can say so: that a module answers the shell proves
/// little, because the host answers for it.
#[tauri::command(async)]
pub fn keep_update(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    id: ModuleId,
) -> Result<(), Error> {
    library.change(&modules, Some(&id), |store| store.confirm(&id))
}

#[tauri::command(async)]
pub fn undo_update(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    id: ModuleId,
) -> Result<(), Error> {
    library.change(&modules, Some(&id), |store| {
        Ok(store
            .packages
            .rollback(&id, &store.trust, &mut store.data)?)
    })
}

/// Removes the package. The module's data stays.
#[tauri::command(async)]
pub fn uninstall_module(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    id: ModuleId,
) -> Result<(), Error> {
    library.change(&modules, Some(&id), |store| {
        // First, because a refusal must not take the user's way back.
        store.packages.ensure_unused(&id)?;
        store.confirm(&id)?;
        store.packages.uninstall(&id, &mut store.data)?;
        // The module is gone, so this is no reason to say that it failed.
        if let Err(error) = store.data.forget_work_without_data(&id) {
            eprintln!("modules: work of {id} could not be removed: {error}");
        }
        Ok(())
    })
}

/// Deletes for good what an uninstalled module has stored. The interface asks the user first.
#[tauri::command(async)]
pub fn delete_module_data(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    id: ModuleId,
) -> Result<(), Error> {
    library.change(&modules, Some(&id), |store| {
        Ok(store.packages.delete_data(&id, &mut store.data)?)
    })
}

/// Lets a module run or not. Its package and its data stay.
#[tauri::command(async)]
pub fn enable_module(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    id: ModuleId,
    enabled: bool,
) -> Result<(), Error> {
    library.change(&modules, Some(&id), |store| store.enable(&id, enabled))
}

/// Shows a module in the list and in the search or not. It works all the same.
#[tauri::command(async)]
pub fn show_module(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    id: ModuleId,
    shown: bool,
) -> Result<(), Error> {
    library.change(&modules, None, |store| store.show(&id, shown))
}

impl Library {
    /// Without a registry there is nothing to install. A store that cannot be opened is reported
    /// when the user looks at the modules; the rest of Qne works without it.
    pub fn open(
        registry: Option<Registry>,
        directory: &Path,
        modules: &Modules,
        storage: Arc<Storage>,
    ) -> Self {
        let Some(registry) = registry else {
            return Self(Ok(Mutex::new(None)));
        };
        Self(Store::open(registry, directory, storage).map(|mut store| {
            store.publish(modules);
            Mutex::new(Some(store))
        }))
    }

    /// Runs `open`, which makes module data reachable, while nothing changes a module, and then
    /// finishes what had to wait for the data.
    pub fn when_opened<E>(
        &self,
        modules: &Modules,
        open: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let Ok(mut guard) = self.lock() else {
            return open();
        };
        open()?;
        if let Some(store) = guard.as_mut() {
            if store.recover().is_err() {
                eprintln!("modules: what was interrupted could not be finished");
            }
            store.publish(modules);
            store.data.storage().wake();
        }
        Ok(())
    }

    fn list(&self, modules: &Modules) -> Result<Overview, Error> {
        let store = self.lock()?;
        let listed = match &*store {
            Some(store) => store.list(modules)?,
            None => modules
                .packages()
                .iter()
                .map(|(id, package)| Listed {
                    id: id.clone(),
                    names: package.names.clone(),
                    status: Status::Ready,
                    enabled: true,
                    hidden: false,
                    version: Some(package.manifest.version.to_string()),
                    undoable: false,
                    publisher: None,
                    offer: None,
                    network: package.hosts().map(|_| modules.may_use_network(id)),
                    data: None,
                })
                .collect(),
        };
        Ok(Overview {
            store: store.is_some(),
            catalog: store.as_ref().and_then(Store::list_age),
            modules: listed,
        })
    }

    /// The list stays usable while something loads: nothing is locked meanwhile.
    async fn refresh(&self, modules: &Modules, downloads: &Downloads) -> Result<(), Error> {
        let source = self.with(|store| Ok(store.source.clone()))?;
        let Source::Web(base) = source else {
            return self.change(modules, None, Store::refresh_from_folder);
        };
        for _ in 0..MAX_ROOTS {
            let next = self.with(|store| Ok(store.trust.root_version()))? + 1;
            let url = join(&base, &format!("{next}.root.dsse.json"))?;
            match downloads.small(&url, MAX_ROOT_BYTES, None).await? {
                Small::New { bytes, .. } => {
                    self.change(modules, None, |store| {
                        Ok(store.trust.update_root(&bytes)?)
                    })?;
                }
                Small::Missing | Small::Unchanged => break,
            }
        }
        let tag = self.with(|store| Ok(store.tag()))?;
        let url = join(&base, CATALOG)?;
        let loaded = downloads.small(&url, MAX_CATALOG_BYTES, tag.as_deref());
        match loaded.await? {
            Small::New { bytes, tag } => self.change(modules, None, |store| {
                (store.trust).update_catalog(&bytes, SystemTime::now())?;
                store.keep_tag(tag.as_deref());
                store.sweep();
                Ok(())
            }),
            // The same list, which may have expired since.
            Small::Unchanged => self.with(|store| match store.list_age() {
                Some(age) if !age.expired => Ok(()),
                _ => Err(Error::Rejected),
            }),
            Small::Missing => Err(Error::Unreachable),
        }
    }

    /// Loads the package if needed, and then installs it. The installed version can be used until
    /// then.
    async fn install(
        &self,
        modules: &Modules,
        downloads: &Downloads,
        id: &ModuleId,
        version: &str,
    ) -> Result<(), Error> {
        let install = || self.change(modules, Some(id), |store| store.install(id, version));
        let wanted = self.with(|store| store.wanted(id, version))?;
        let Some((url, size, file)) = wanted else {
            return install();
        };
        // Rather than after loading all of it.
        if modules.is_open(id) {
            return Err(Error::Open);
        }
        self.with(|store| {
            store.remove_other_parts(id, &file);
            Ok(())
        })?;
        let done = downloads.package(id, &url, size, &file, || {
            let result = install();
            // Otherwise it is needed for the next attempt.
            if matches!(result, Ok(()) | Err(Error::Rejected | Error::Stuck)) {
                let _ = fs::remove_file(&file);
            }
            result
        });
        done.await?
    }

    fn with<T>(&self, read: impl FnOnce(&Store) -> Result<T, Error>) -> Result<T, Error> {
        read(self.lock()?.as_ref().ok_or(Error::Failed)?)
    }

    /// Runs `action`, refusing while `closed` is open, and then updates what may run.
    fn change(
        &self,
        modules: &Modules,
        closed: Option<&ModuleId>,
        action: impl FnOnce(&mut Store) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut guard = self.lock()?;
        let store = guard.as_mut().ok_or(Error::Failed)?;
        if let Some(id) = closed {
            // Nothing can open it from here on. `publish` puts it back if it may run.
            let removed = modules.packages().remove(id);
            if modules.is_open(id) {
                if let Some(package) = removed {
                    modules.packages().insert(id.clone(), package);
                }
                return Err(Error::Open);
            }
            // What it stored last belongs to the data that is about to be copied.
            modules.forget_closed(id);
            store.data.storage().settle();
        }
        let result = store.adopt_restored().and_then(|()| action(store));
        store.publish(modules);
        // Work that waited for a module to run again.
        store.data.storage().wake();
        result
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Option<Store>>, Error> {
        let store = self.0.as_ref().map_err(|error| *error)?;
        // The store is made to be stopped anywhere, so a panic leaves it usable.
        Ok(store.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Store {
    fn open(registry: Registry, directory: &Path, storage: Arc<Storage>) -> Result<Self, Error> {
        let trust = TrustStore::open(&directory.join("trust"), &registry.root)?;
        let packages = PackageStore::open(&directory.join("store"), Limits::default())?;
        let mut store = Self {
            trust,
            packages,
            source: registry.source,
            downloads: directory.join("downloads"),
            data: ModuleData::new(storage, directory.join("snapshots")),
            directory: directory.to_owned(),
            enabled: Choices::load(directory, ENABLED),
            hidden: load_hidden(directory),
            names: BTreeMap::new(),
        };
        store.recover()?;
        // The last trusted catalog still counts if this one cannot be used. From the internet it
        // is loaded only when the user asks.
        let _ = store.refresh_from_folder();
        store.sweep();
        Ok(store)
    }

    /// After a restore, whose data the records of the modules do not know yet. The process may have
    /// ended in between.
    fn adopt_restored(&mut self) -> Result<(), Error> {
        let storage = self.data.storage();
        if let Some(restored) = storage.restored().map_err(failed)? {
            self.packages.adopt_restored(&states(&restored))?;
            self.data.forget_markers().map_err(failed)?;
            storage.forget_restored().map_err(failed)?;
        }
        Ok(())
    }

    /// Whether the records are still about data that a restore has replaced.
    pub fn is_behind(&self) -> bool {
        !matches!(self.data.storage().restored(), Ok(None))
    }

    pub fn data_states(&self) -> Result<BTreeMap<ModuleId, DataState>, StoreError> {
        self.packages.data_states()
    }

    pub fn check_restored(
        &self,
        data: &BTreeMap<ModuleId, DataState>,
        readable: bool,
    ) -> Result<(), StoreError> {
        self.packages.check_restored(data, readable)
    }

    pub fn recover(&mut self) -> Result<(), Error> {
        self.adopt_restored()?;
        for (id, error) in self.packages.recover(&mut self.data)?.failed {
            eprintln!("{id}: {error}");
        }
        Ok(())
    }

    fn refresh_from_folder(&mut self) -> Result<(), Error> {
        let Source::Folder(folder) = &self.source else {
            return Ok(());
        };
        let catalog = fs::read(folder.join(CATALOG)).map_err(failed)?;
        Ok(self.trust.update_catalog(&catalog, SystemTime::now())?)
    }

    fn list_age(&self) -> Option<ListAge> {
        self.trust.catalog().map(|catalog| ListAge {
            generated: catalog.generated_at,
            expired: catalog.expires_at.is_reached(SystemTime::now()),
        })
    }

    /// What the server called the catalog that is here now.
    fn tag(&self) -> Option<String> {
        self.trust.catalog()?;
        fs::read_to_string(self.downloads.join("catalog.tag")).ok()
    }

    /// Without it the catalog is loaded again next time, which does no harm.
    fn keep_tag(&self, tag: Option<&str>) {
        let file = self.downloads.join("catalog.tag");
        let _ = match tag {
            Some(tag) => fs::create_dir_all(&self.downloads).and_then(|()| fs::write(file, tag)),
            None => fs::remove_file(file),
        };
    }

    /// Removes parts of packages that the catalog no longer names.
    fn sweep(&self) {
        let modules = self.trust.catalog().into_iter().flat_map(|c| &c.modules);
        let known: BTreeSet<String> = modules
            .flat_map(|module| &module.releases)
            .map(|release| format!("{}.part", release.sha256))
            .collect();
        for entry in fs::read_dir(&self.downloads)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".part") && !known.contains(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// So that versions which nobody will finish loading do not add up.
    fn remove_other_parts(&self, id: &ModuleId, keep: &Path) {
        let module = self.trust.catalog().and_then(|catalog| catalog.module(id));
        for release in module.into_iter().flat_map(|module| &module.releases) {
            let part = self.part(release);
            if part != keep {
                let _ = fs::remove_file(part);
            }
        }
    }

    /// The newest version, if it is the one that the user saw.
    fn agreed(&self, id: &ModuleId, version: &str) -> Result<Authorized, Error> {
        let release = self.offer(id, SystemTime::now()).ok_or(Error::Failed)?;
        // The user agreed to this version and its permissions, not to a newer one.
        if release.release().version.to_string() != version {
            return Err(Error::Failed);
        }
        Ok(release)
    }

    /// Where to load a package from, how large it is, and where to put it. None if it is here.
    fn wanted(&self, id: &ModuleId, version: &str) -> Result<Option<(Url, u64, PathBuf)>, Error> {
        let agreed = self.agreed(id, version)?;
        let Source::Web(_) = self.source else {
            return Ok(None);
        };
        let release = agreed.release();
        if release.size > Limits::default().package_bytes {
            return Err(Error::Rejected);
        }
        let url = release.url.parse().map_err(failed)?;
        Ok(Some((url, release.size, self.part(release))))
    }

    fn part(&self, release: &Release) -> PathBuf {
        self.downloads.join(format!("{}.part", release.sha256))
    }

    fn install(&mut self, id: &ModuleId, version: &str) -> Result<(), Error> {
        let now = SystemTime::now();
        let release = self.agreed(id, version)?;
        let package = match &self.source {
            Source::Folder(folder) => folder.join(format!("{id}-{version}.wmod")),
            Source::Web(_) => self.part(release.release()),
        };
        let package = File::open(package).map_err(failed)?;
        // After damaged records nobody knows what the data was. That there is none settles it.
        let data_dir = self.packages.data_dir(id);
        let unknown = if self.data.is_empty(id, &data_dir).map_err(failed)? {
            UnknownData::Adopt
        } else {
            UnknownData::Refuse
        };
        let (trust, data) = (&self.trust, &mut self.data);
        let installed =
            (self.packages).install_with(&release, trust, package, now, unknown, data)?;
        if let Err(error) = Package::read(&self.packages.package_dir(id, &installed)) {
            // Verified, but not something this app can run.
            eprintln!("{id}: {error}");
            let undone = self.packages.rollback(id, trust, data);
            // Refused if the version before has been withdrawn, for example.
            return Err(match undone {
                Ok(()) => Error::Rejected,
                Err(error) => {
                    failed(error);
                    Error::Stuck
                }
            });
        }
        // A first version has nothing to go back to.
        match self.packages.active(id)? {
            Some(active) if active.previous.is_none() => {
                // Whoever installs a module wants to see and use it, whatever was chosen before.
                self.show(id, true)?;
                self.set_enabled(id, true)?;
                self.confirm(id)
            }
            _ => Ok(()),
        }
    }

    fn confirm(&mut self, id: &ModuleId) -> Result<(), Error> {
        match self.packages.confirm(id, &mut self.data) {
            // A damaged module has nothing to confirm either.
            Ok(()) | Err(StoreError::NothingPending | StoreError::Corrupted(_)) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn enable(&mut self, id: &ModuleId, enabled: bool) -> Result<(), Error> {
        let installed = self.packages.installed()?;
        if !installed.contains_key(id) {
            return Err(Error::Failed);
        }
        let needs = |(other, module): (&ModuleId, &Installed)| {
            self.enabled.allows(other) && module.dependencies.contains_key(id)
        };
        // Otherwise it would take others down without a word.
        if !enabled && installed.iter().any(needs) {
            return Err(Error::Required);
        }
        self.set_enabled(id, enabled)
    }

    fn set_enabled(&mut self, id: &ModuleId, enabled: bool) -> Result<(), Error> {
        if self.enabled.allows(id) == enabled {
            return Ok(());
        }
        let mut choices = self.enabled.clone();
        choices.set(id, enabled);
        choices.save(&self.directory, ENABLED).map_err(failed)?;
        self.enabled = choices;
        Ok(())
    }

    fn show(&mut self, id: &ModuleId, shown: bool) -> Result<(), Error> {
        let mut hidden = self.hidden.clone();
        let changed = if shown {
            hidden.remove(id)
        } else {
            hidden.insert(id.clone())
        };
        if changed {
            let bytes = serde_json::to_vec_pretty(&hidden).map_err(failed)?;
            crate::preferences::replace(&self.directory, HIDDEN, &bytes).map_err(failed)?;
            self.hidden = hidden;
        }
        Ok(())
    }

    /// The newest version that can be installed over what is there.
    fn offer(&self, id: &ModuleId, now: SystemTime) -> Option<Authorized> {
        let active = match self.packages.active(id) {
            Ok(active) => active,
            // Installing it again repairs it.
            Err(StoreError::Corrupted(_)) => None,
            Err(_) => return None,
        };
        let revoked = |a: &Active| self.trust.revocation(id, &a.current.version).is_some();
        if active.as_ref().is_some_and(|a| !a.confirmed && !revoked(a)) {
            return None;
        }
        let releases = &self.trust.catalog()?.module(id)?.releases;
        releases
            .iter()
            .filter(|r| {
                active
                    .as_ref()
                    .is_none_or(|a| r.version.cmp_precedence(&a.current.version).is_gt())
            })
            .filter_map(|r| {
                let environment = environment().ok()?;
                (self.trust.authorize(id, &r.version, &environment, now)).ok()
            })
            .max_by(|a, b| a.release().version.cmp_precedence(&b.release().version))
    }

    fn list(&self, modules: &Modules) -> Result<Vec<Listed>, Error> {
        let now = SystemTime::now();
        let health = self.packages.health(&self.trust)?;
        let offered = self.trust.catalog().into_iter().flat_map(|c| &c.modules);
        let data = self.data.storage().sizes();
        let ids = health.keys().chain(offered.map(|m| &m.id));
        let ids: BTreeSet<&ModuleId> = ids.chain(data.keys()).collect();
        let runnable = modules.packages();
        let listed = ids.into_iter().filter_map(|id| {
            let active = self.packages.active(id).ok().flatten();
            let status = match health.get(id) {
                None => Status::NotInstalled,
                Some(Health::Healthy) if runnable.contains_key(id) => Status::Ready,
                Some(Health::Healthy) if self.names.contains_key(id) => {
                    if self.enabled.allows(id) {
                        // What it needs is disabled.
                        Status::MissingDependency
                    } else {
                        Status::Disabled
                    }
                }
                Some(Health::Revoked) => Status::Revoked,
                Some(Health::MissingDependency) => Status::MissingDependency,
                Some(_) => Status::Damaged,
            };
            let before = active.as_ref().map(|a| a.current.permissions.as_slice());
            let before: &[PermissionRequest] = before.unwrap_or_default();
            let publisher = self.trust.catalog().and_then(|catalog| {
                let publisher = catalog.publisher(&catalog.module(id)?.publisher)?;
                Some(publisher.display_name.clone())
            });
            let offer = self.offer(id, now).map(|release| Offer {
                version: release.release().version.to_string(),
                size: release.release().size,
                permissions: permission_diff(before, &release.release().permissions).added,
            });
            if matches!(status, Status::NotInstalled) && offer.is_none() && !data.contains_key(id) {
                return None;
            }
            Some(Listed {
                id: id.clone(),
                names: self.names.get(id).cloned().unwrap_or_default(),
                status,
                enabled: self.enabled.allows(id),
                hidden: self.hidden.contains(id),
                version: active.as_ref().map(|a| a.current.version.to_string()),
                undoable: active.is_some_and(|a| !a.confirmed),
                publisher,
                offer,
                network: (runnable.get(id).and_then(Package::hosts))
                    .map(|_| modules.may_use_network(id)),
                data: data.get(id).copied(),
            })
        });
        Ok(listed.collect())
    }

    /// Lets exactly the healthy modules run that are enabled, with everything that they need.
    pub fn publish(&mut self, modules: &Modules) {
        self.names.clear();
        if self.is_behind() {
            // An old version could run on newer data.
            return modules.publish(BTreeMap::new());
        }
        let mut runnable = BTreeMap::new();
        let health = self.packages.health(&self.trust).unwrap_or_default();
        for (id, _) in health.into_iter().filter(|(_, h)| *h == Health::Healthy) {
            let Ok(Some(active)) = self.packages.active(&id) else {
                continue;
            };
            match Package::read(&self.packages.package_dir(&id, &active.current)) {
                Ok(package) => {
                    self.names.insert(id.clone(), package.names.clone());
                    if self.enabled.allows(&id) {
                        runnable.insert(id, package);
                    }
                }
                Err(error) => eprintln!("{id}: {error}"),
            }
        }
        // Each round may take away what another one needs.
        loop {
            let there: BTreeSet<ModuleId> = runnable.keys().cloned().collect();
            runnable.retain(|_, package: &mut Package| {
                (package.manifest.dependencies.keys()).all(|id| there.contains(id))
            });
            if runnable.len() == there.len() {
                break;
            }
        }
        modules.publish(runnable);
    }
}

/// If this is lost, modules are seen that the user had hidden.
fn load_hidden(directory: &Path) -> BTreeSet<ModuleId> {
    let Ok(bytes) = fs::read(directory.join(HIDDEN)) else {
        return BTreeSet::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        eprintln!("{HIDDEN}: {error}");
        BTreeSet::new()
    })
}

fn environment() -> Result<Environment, Error> {
    // The SDK has no version of its own yet, so it moves with the app.
    let version = env!("CARGO_PKG_VERSION");
    Ok(Environment {
        core_version: version.parse().map_err(|_| Error::Failed)?,
        sdk_version: version.parse().map_err(|_| Error::Failed)?,
        platform: Platform::WindowsX64,
    })
}

fn join(base: &Url, name: &str) -> Result<Url, Error> {
    base.join(name).map_err(failed)
}

fn failed(error: impl std::fmt::Display) -> Error {
    eprintln!("modules: {error}");
    Error::Failed
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Unreachable => Self::Unreachable,
            Failure::Wrong => Self::Rejected,
            Failure::Cancelled => Self::Cancelled,
            Failure::Busy | Failure::Disk => Self::Failed,
        }
    }
}

impl From<TrustError> for Error {
    fn from(error: TrustError) -> Self {
        eprintln!("modules: {error}");
        match error {
            TrustError::Io(_) | TrustError::Locked => Self::Failed,
            _ => Self::Rejected,
        }
    }
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        eprintln!("modules: {error}");
        match error {
            StoreError::RequiredBy(_) => Self::Required,
            StoreError::Trust(_)
            | StoreError::Digest
            | StoreError::Archive(_)
            | StoreError::ManifestDigest
            | StoreError::Manifest(_)
            | StoreError::Mismatch(_)
            | StoreError::NotOfficial => Self::Rejected,
            _ => Self::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn without_a_registry_nothing_can_be_installed() {
        let root = tempfile::tempdir().unwrap();
        let modules = Modules::default();
        let library = Library::open(None, root.path(), &modules, Arc::default());
        let overview = library.list(&modules).unwrap();
        assert!(!overview.store && overview.modules.is_empty());
        let changed = library.change(&modules, None, Store::refresh_from_folder);
        assert_eq!(changed, Err(Error::Failed));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_root_that_cannot_be_verified_opens_no_store() {
        let root = tempfile::tempdir().unwrap();
        let modules = Modules::default();
        let registry = Registry {
            root: b"{}".to_vec(),
            source: Source::Folder(root.path().to_owned()),
        };
        let library = Library::open(
            Some(registry),
            &root.path().join("modules"),
            &modules,
            Arc::default(),
        );
        assert_eq!(library.list(&modules).err(), Some(Error::Rejected));
    }
}
