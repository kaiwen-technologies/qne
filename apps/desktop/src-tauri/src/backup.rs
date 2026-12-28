//! Backups that the user makes and restores (ADR-0014). The user picks every folder in a dialog of
//! Windows that the host opens, so no page ever names a path.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

use qne_core::ModuleId;
use qne_module_data::Origin;
use qne_package_manager::{DataState, DataVersion, StoreError};
use tauri::{State, WebviewWindow};
use time::{OffsetDateTime, macros::format_description};

use crate::{
    library::Library,
    modules::Modules,
    storage::{Status, Storage},
};

/// What the interface can tell the user. Details go to the log.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Error {
    /// There is no open profile to back up.
    Closed,
    /// All modules have to be closed first.
    Open,
    /// The folder holds no finished backup.
    NoBackup,
    /// The passphrase is not the one of the backup, or the backup is damaged.
    Wrong,
    /// A newer Qne made the backup.
    Newer,
    /// An installed module is too old for the data in the backup, or not the one that wrote it.
    Module,
    /// An update still has to be kept or undone.
    Unsettled,
    /// There is no room.
    Full,
    /// The data has been replaced, but Qne has to start again to finish.
    Restart,
    Failed,
}

impl From<qne_storage::Error> for Error {
    fn from(error: qne_storage::Error) -> Self {
        use qne_storage::Error as Storage;
        eprintln!("backup: {error}");
        match error {
            Storage::RecoveryFailed => Self::Wrong,
            Storage::NewerSchema { .. } => Self::Newer,
            Storage::SourceNotSelfContained | Storage::BadEnvelope => Self::NoBackup,
            Storage::Io(error) if error.kind() == io::ErrorKind::StorageFull => Self::Full,
            Storage::Sqlite(error) => qne_module_data::Error::from(error).into(),
            _ => Self::Failed,
        }
    }
}

impl From<qne_module_data::Error> for Error {
    fn from(error: qne_module_data::Error) -> Self {
        match error {
            qne_module_data::Error::Full => Self::Full,
            error => {
                eprintln!("backup: {error}");
                Self::Failed
            }
        }
    }
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        eprintln!("backup: {error}");
        match error {
            StoreError::Unconfirmed => Self::Unsettled,
            StoreError::UnknownData
            | StoreError::PublisherChanged(_)
            | StoreError::DataSchemaDowngrade { .. } => Self::Module,
            _ => Self::Failed,
        }
    }
}

/// The backup that the user picked last.
#[derive(Default)]
pub struct Picked(Mutex<Option<PathBuf>>);

/// Makes a backup in a folder that the user picks, and returns where it is. None if the user picked
/// nothing.
#[tauri::command(async)]
pub fn back_up(
    window: WebviewWindow,
    library: State<'_, Library>,
    storage: State<'_, Arc<Storage>>,
    title: String,
) -> Result<Option<String>, Error> {
    let Some(folder) = pick(&window, &title, false) else {
        return Ok(None);
    };
    let backup = folder.join(name(SystemTime::now()).ok_or(Error::Failed)?);
    library.back_up(&storage, &backup)?;
    Ok(Some(backup.display().to_string()))
}

/// Lets the user pick a backup, and returns its name.
#[tauri::command(async)]
pub fn pick_backup(
    window: WebviewWindow,
    picked: State<'_, Picked>,
    title: String,
) -> Result<Option<String>, Error> {
    let Some(folder) = pick(&window, &title, true) else {
        return Ok(None);
    };
    if !qne_storage::is_backup(&folder) {
        return Err(Error::NoBackup);
    }
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    let name = name.to_string_lossy().into_owned();
    *picked.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder);
    Ok(Some(name))
}

/// Replaces all data with the picked backup. The interface asks the user first.
#[tauri::command(async)]
pub fn restore_backup(
    library: State<'_, Library>,
    modules: State<'_, Modules>,
    storage: State<'_, Arc<Storage>>,
    picked: State<'_, Picked>,
    passphrase: String,
) -> Result<(), Error> {
    let picked = (picked.0.lock().unwrap_or_else(PoisonError::into_inner)).clone();
    let backup = picked.ok_or(Error::NoBackup)?;
    library.restore(&modules, &storage, &backup, &passphrase)
}

fn name(now: SystemTime) -> Option<String> {
    let format =
        format_description!("Qne backup [year]-[month]-[day] [hour].[minute].[second] UTC");
    OffsetDateTime::from(now).format(&format).ok()
}

/// Tests have nobody to answer a dialog, so they name the folder. A backup is then the newest one
/// in it.
#[cfg(feature = "dev-modules")]
fn pick(window: &WebviewWindow, title: &str, backup: bool) -> Option<PathBuf> {
    let Some(folder) = std::env::var_os("QNE_DEV_FOLDER") else {
        return ask(window, title);
    };
    let folder = PathBuf::from(folder);
    if !backup {
        return Some(folder);
    }
    let entries = std::fs::read_dir(folder).ok()?.flatten();
    entries.map(|entry| entry.path()).max()
}

#[cfg(not(feature = "dev-modules"))]
fn pick(window: &WebviewWindow, title: &str, _backup: bool) -> Option<PathBuf> {
    ask(window, title)
}

fn ask(window: &WebviewWindow, title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_parent(window)
        .pick_folder()
}

pub fn origins(states: BTreeMap<ModuleId, DataState>) -> BTreeMap<ModuleId, Origin> {
    let known = states.into_iter().filter_map(|(module, state)| {
        let DataVersion::Known { version, schema } = state.version else {
            return None;
        };
        let origin = Origin {
            publisher: state.publisher?,
            version: version.to_string(),
            data_schema: schema,
        };
        Some((module, origin))
    });
    known.collect()
}

/// The other way round. What cannot be read is unknown.
pub fn states(backup: &qne_module_data::Backup) -> BTreeMap<ModuleId, DataState> {
    let state = |origin: &Option<Origin>| {
        let known = origin.as_ref().and_then(|origin| {
            Some(DataState {
                publisher: Some(origin.publisher.clone()),
                version: DataVersion::Known {
                    version: origin.version.parse().ok()?,
                    schema: origin.data_schema,
                },
            })
        });
        known.unwrap_or(DataState {
            publisher: None,
            version: DataVersion::Unknown,
        })
    };
    (backup.modules.iter())
        .map(|(module, origin)| (module.clone(), state(origin)))
        .collect()
}

impl Library {
    /// While nothing changes a module, so that the backup says the truth about its data.
    fn back_up(&self, storage: &Storage, backup: &Path) -> Result<(), Error> {
        let store = self.lock().map_err(|_| Error::Failed)?;
        let origins = match store.as_ref() {
            // Its records would be about the data from before the last restore.
            Some(store) if store.is_behind() => return Err(Error::Failed),
            Some(store) => origins(store.data_states()?),
            None => BTreeMap::new(),
        };
        storage.back_up(backup, &origins)
    }

    fn restore(
        &self,
        modules: &Modules,
        storage: &Storage,
        backup: &Path,
        passphrase: &str,
    ) -> Result<(), Error> {
        let mut guard = self.lock().map_err(|_| Error::Failed)?;
        let readable = storage.status() == Status::Open;
        // Nothing can be opened from here on, until they are put back.
        let runnable = std::mem::take(&mut *modules.packages());
        let result = if modules.newest().is_some() {
            Err(Error::Open)
        } else {
            // What they stored last must not end up in the restored data.
            modules.forget_all_closed();
            storage.restore(backup, passphrase, |restored| match guard.as_ref() {
                Some(store) => Ok(store.check_restored(&states(restored), readable)?),
                None => Ok(()),
            })
        };
        let Some(store) = guard.as_mut() else {
            *modules.packages() = runnable;
            return result;
        };
        let adopted = match result {
            Ok(()) => store.recover().map_err(|_| Error::Restart),
            Err(_) => Ok(()),
        };
        store.publish(modules);
        result.and(adopted)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn a_backup_is_named_by_its_time() {
        let time = UNIX_EPOCH + Duration::from_secs(1_798_425_845);
        assert_eq!(name(time).unwrap(), "Qne backup 2026-12-28 02.44.05 UTC");
    }
}
