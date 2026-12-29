//! One profile directory:
//!
//! ```text
//! LOCK               held while the profile is open
//! CURRENT            name of the live generation
//! gen-<random>/      qne.db, key.dpapi, key.recovery
//! new-<random>/      a generation being built
//! before-update/     the live generation as it was before a newer Qne changed its schema
//! ```
//!
//! The database keeps a copy of the recovery envelope, so that a damaged `key.recovery` is
//! detected and can be rewritten.
//!
//! Creation and restore build a generation as `new-<random>`, then replace `CURRENT` with
//! `gen-<random>`, then rename the directory to that name. Replacing `CURRENT` is the one step
//! that publishes: `CURRENT` is only ever written for a generation that is complete, so a process
//! killed before the rename leaves something the next open can safely finish. A `new-*` that
//! `CURRENT` never named holds no live data. Superseded generations are kept.
//!
//! Nothing is ever written to a `new-*` through an open profile, because opening renames it first.
//! So once the live generation has opened, any other `new-*` is a leftover and is removed.

use std::{
    fmt::Write as _,
    fs::{self, File, TryLockError},
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, Transaction};

use crate::{
    Database, DatabaseKey, Error, Schema,
    db::{check_versions, connect, copy, verify},
    dpapi,
    envelope::RecoveryEnvelope,
    key::random,
};

const CURRENT: &str = "CURRENT";
const DATABASE: &str = "qne.db";
const OS_KEY: &str = "key.dpapi";
const RECOVERY: &str = "key.recovery";
const LIVE: &str = "gen-";
const STAGING: &str = "new-";
const BEFORE_UPDATE: &str = "before-update";
/// Waits between attempts at a rename that Windows refuses for the moment, about 1.3 s in all.
const RENAME_RETRIES_MS: [u64; 7] = [10, 20, 40, 80, 160, 320, 640];
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
use crash_tests::reach;
/// Marks a step at which the crash tests kill the process.
#[cfg(not(test))]
fn reach(_step: &str) {}

const PROFILE_SCHEMA: Schema = Schema {
    owner: "qne.profile",
    migrations: &["CREATE TABLE recovery_envelope (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             envelope BLOB NOT NULL
         ) STRICT;"],
};

/// Whether this folder looks like a finished backup. Only restoring it proves that it is one.
pub fn is_backup(folder: &Path) -> bool {
    [DATABASE, RECOVERY]
        .iter()
        .all(|name| folder.join(name).is_file())
}

pub struct Profile {
    database: Database,
    /// For the copies in backups.
    key: DatabaseKey,
    generation: PathBuf,
    /// Held while the recovery file and its copy in the database may differ, and by whoever reads both.
    recovery: Mutex<()>,
    // Declared last so the database closes before the lock is released.
    _lock: File,
}

impl Profile {
    /// Creates a profile with a new random key, protected for the current Windows user and
    /// recoverable with `passphrase`. [`Error::PublicationPending`] means the profile exists and
    /// the next open completes it.
    pub fn create(dir: &Path, passphrase: &str, schemas: &[Schema]) -> Result<Self, Error> {
        fs::create_dir_all(dir)?;
        let lock = lock(dir)?;
        if dir.join(CURRENT).try_exists()? {
            return Err(Error::AlreadyExists);
        }
        if holds_generations(dir)? {
            return Err(Error::OrphanedData);
        }
        let key = DatabaseKey::generate()?;
        let envelope = RecoveryEnvelope::seal(&key, passphrase)?.to_bytes()?;
        let staging = Staging::new(dir)?;
        Self::fill(&staging.path, &key, envelope, schemas)?;
        let generation = staging.publish()?;
        let database = Database::open(&generation.join(DATABASE), &key, &with_profile(schemas))?;
        Ok(Self {
            database,
            key,
            generation,
            recovery: Mutex::new(()),
            _lock: lock,
        })
    }

    /// Writes a complete generation and closes it.
    fn fill(
        generation: &Path,
        key: &DatabaseKey,
        envelope: Vec<u8>,
        schemas: &[Schema],
    ) -> Result<(), Error> {
        write_durably(&generation.join(RECOVERY), &envelope)?;
        write_durably(&generation.join(OS_KEY), &dpapi::protect(key.as_bytes())?)?;
        reach("keys-written");
        let database = Database::create(&generation.join(DATABASE), key, &with_profile(schemas))?;
        database.write(move |tx| {
            tx.execute(
                "INSERT INTO recovery_envelope (id, envelope) VALUES (1, ?1)",
                [envelope],
            )?;
            Ok::<_, Error>(())
        })?;
        drop(database);
        reach("database-built");
        Ok(())
    }

    /// Opens with the key protected by Windows. [`Error::OsKeyUnavailable`] means that
    /// [`Profile::recover`] is needed.
    pub fn open(dir: &Path, schemas: &[Schema]) -> Result<Self, Error> {
        let (lock, generation) = lock_existing(dir)?;
        let protected = fs::read(generation.join(OS_KEY)).map_err(|_| Error::OsKeyUnavailable)?;
        let key = DatabaseKey::from_slice(&dpapi::unprotect(&protected)?)
            .ok_or(Error::OsKeyUnavailable)?;
        let database = open_database(dir, &generation, &key, schemas)?;
        remove_unfinished(dir, &generation);
        Ok(Self {
            database,
            key,
            generation,
            recovery: Mutex::new(()),
            _lock: lock,
        })
    }

    /// Opens with the recovery passphrase and protects the key for this Windows user again.
    ///
    /// The recovery file that `passphrase` opened counts from then on. If a change of the
    /// passphrase was interrupted, the user may never have heard that it took effect.
    pub fn recover(dir: &Path, passphrase: &str, schemas: &[Schema]) -> Result<Self, Error> {
        let (lock, generation) = lock_existing(dir)?;
        let (key, envelope) = open_envelope(&generation, passphrase)?;
        let database = open_database(dir, &generation, &key, schemas)?;
        let profile = Self {
            database,
            key,
            generation,
            recovery: Mutex::new(()),
            _lock: lock,
        };
        // Before Windows has the key again: opened with that, the copy would replace the file.
        if profile.envelope_copy()? != envelope {
            profile.set_envelope_copy(envelope)?;
        }
        let temporary = profile.generation.join("key.dpapi.new");
        write_durably(&temporary, &dpapi::protect(profile.key.as_bytes())?)?;
        rename(&temporary, &profile.generation.join(OS_KEY))?;
        remove_unfinished(dir, &profile.generation);
        Ok(profile)
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    /// Whether `key.recovery` is what was written when the profile was made. When it is not,
    /// the passphrase can no longer be relied on: call [`Profile::repair_recovery`].
    pub fn recovery_intact(&self) -> Result<bool, Error> {
        Ok(self.intact_envelope()?.is_some())
    }

    /// Rewrites `key.recovery` from the copy in the database. The passphrase stays the same, or
    /// becomes the new one if a change was interrupted.
    pub fn repair_recovery(&self) -> Result<(), Error> {
        let _alone = self.recovery();
        self.write_recovery(&self.envelope_copy()?)
    }

    /// Lets `new` instead of `current` open the data without this Windows account. Backups and
    /// replaced generations keep the passphrase that they have, and the key stays the same.
    ///
    /// The copy in the database decides, so it changes first. A process that ends before the file
    /// follows leaves a file that [`Profile::repair_recovery`] brings in line. If [`Profile::recover`]
    /// is needed before that, `current` opens the file and goes on to count.
    /// [`Error::PublicationPending`] says the same without a crash. On any
    /// other error nothing has changed.
    pub fn change_passphrase(&self, current: &str, new: &str) -> Result<(), Error> {
        let _alone = self.recovery();
        let before = self.envelope_copy()?;
        RecoveryEnvelope::from_bytes(&before)?.open(current)?;
        let after = RecoveryEnvelope::seal(&self.key, new)?.to_bytes()?;
        self.set_envelope_copy(after.clone())?;
        reach("passphrase-recorded");
        self.write_recovery(&after).map_err(|error| {
            // Without this a failed call would take effect later.
            match self.set_envelope_copy(before) {
                Ok(()) => error,
                Err(_) => Error::PublicationPending,
            }
        })?;
        // It would still open with `current`. If it cannot be removed, it is like an old backup.
        let _ = self.forget_copy();
        Ok(())
    }

    /// Deletes the copy from before a newer Qne changed the schema, if there is one.
    pub fn forget_copy(&self) -> Result<(), Error> {
        match self.generation.parent() {
            Some(dir) => remove_if_there(&dir.join(BEFORE_UPDATE)),
            None => Ok(()),
        }
    }

    fn recovery(&self) -> MutexGuard<'_, ()> {
        self.recovery.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_recovery(&self, envelope: &[u8]) -> Result<(), Error> {
        let temporary = self.generation.join("key.recovery.new");
        let written = write_durably(&temporary, envelope).and_then(|()| {
            reach("passphrase-temporary");
            rename(&temporary, &self.generation.join(RECOVERY))
        });
        if written.is_err() {
            // It may belong to a passphrase that does not count.
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    fn set_envelope_copy(&self, envelope: Vec<u8>) -> Result<(), Error> {
        self.database.write(move |tx| {
            tx.execute("UPDATE recovery_envelope SET envelope = ?1", [envelope])?;
            Ok(())
        })
    }

    /// Writes a backup into a new directory: an encrypted snapshot and the recovery envelope.
    /// Restoring it needs the passphrase, not this machine. A directory without the envelope is
    /// an unfinished backup. Fails with [`Error::RecoveryDamaged`], writing nothing, if the
    /// envelope is damaged: such a backup could not be restored.
    pub fn backup(&self, destination: &Path) -> Result<(), Error> {
        self.backup_with(destination, |_| Ok(()))
    }

    /// [`Profile::backup`], after a change to the copy only, which is then verified. If anything
    /// fails, the new directory is removed.
    pub fn backup_with<E: From<Error>>(
        &self,
        destination: &Path,
        change: impl FnOnce(&Transaction<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        // Both parts of a backup need the same passphrase.
        let _alone = self.recovery();
        let envelope = self.intact_envelope()?.ok_or(Error::RecoveryDamaged)?;
        fs::create_dir(destination).map_err(Error::from)?;
        let written = self.write_backup(destination, &envelope, change);
        if written.is_err() {
            let _ = fs::remove_dir_all(destination);
        }
        written
    }

    fn write_backup<E: From<Error>>(
        &self,
        destination: &Path,
        envelope: &[u8],
        change: impl FnOnce(&Transaction<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        let database = destination.join(DATABASE);
        self.database.snapshot(&database)?;
        let mut connection = connect(&database, &self.key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        // Without a log beside it, the file is all there is to the backup.
        connection
            .query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))
            .map_err(Error::from)?;
        let transaction = connection.transaction().map_err(Error::from)?;
        change(&transaction)?;
        transaction.commit().map_err(Error::from)?;
        verify(&connection)?;
        connection
            .close()
            .map_err(|(_, error)| Error::from(error))?;
        let file = File::options().write(true).open(&database);
        file.and_then(|file| file.sync_all()).map_err(Error::from)?;
        Ok(write_durably(&destination.join(RECOVERY), envelope)?)
    }

    fn intact_envelope(&self) -> Result<Option<Vec<u8>>, Error> {
        let copy = self.envelope_copy()?;
        // An unreadable file is as useless as a damaged one.
        let file = fs::read(self.generation.join(RECOVERY)).ok();
        Ok(file.filter(|file| *file == copy))
    }

    fn envelope_copy(&self) -> Result<Vec<u8>, Error> {
        self.database.read(|connection| {
            Ok(
                connection.query_row("SELECT envelope FROM recovery_envelope", [], |row| {
                    row.get(0)
                })?,
            )
        })
    }

    /// Copies a backup beside the live data and verifies it. Nothing changes until
    /// [`StagedRestore::activate`].
    pub fn stage_restore(
        dir: &Path,
        backup: &Path,
        passphrase: &str,
        schemas: &[Schema],
    ) -> Result<StagedRestore, Error> {
        fs::create_dir_all(dir)?;
        let lock = lock(dir)?;
        // Pages still in a log would be left behind by copying the database file.
        for sidecar in ["qne.db-wal", "qne.db-journal"] {
            if fs::metadata(backup.join(sidecar)).is_ok_and(|metadata| metadata.len() > 0) {
                return Err(Error::SourceNotSelfContained);
            }
        }
        let (key, envelope) = open_envelope(backup, passphrase)?;
        let staged = StagedRestore {
            staging: Staging::new(dir)?,
            key,
            _lock: lock,
        };
        let key = &staged.key;
        let generation = &staged.staging.path;
        let database = generation.join(DATABASE);
        fs::copy(backup.join(DATABASE), &database)?;
        write_durably(&generation.join(RECOVERY), &envelope)?;
        reach("copied");
        {
            let connection = connect(&database, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            check_versions(&connection, &with_profile(schemas))?;
            verify(&connection)?;
        }
        File::options().write(true).open(&database)?.sync_all()?;
        write_durably(&generation.join(OS_KEY), &dpapi::protect(key.as_bytes())?)?;
        reach("verified");
        Ok(staged)
    }
}

/// A verified restore that is not yet live. Dropping it discards the staged copy.
pub struct StagedRestore {
    staging: Staging,
    key: DatabaseKey,
    // Declared last so the staged copy is removed while the lock is held.
    _lock: File,
}

impl StagedRestore {
    /// Looks into the restored database before it is live. It may have an older schema than this
    /// build, because it is migrated only when it is opened.
    pub fn read<T, E: From<Error>>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let database = self.staging.path.join(DATABASE);
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
        operation(&connect(&database, &self.key, flags)?)
    }

    /// Makes the restored data live. The replaced generation stays on disk.
    ///
    /// On [`Error::PublicationPending`] the restored data takes effect at the next open. On any
    /// other error the previous data stays live.
    pub fn activate(self) -> Result<(), Error> {
        self.staging.publish()?;
        Ok(())
    }
}

/// A generation being built. Dropping it removes it, unless `CURRENT` names it.
struct Staging {
    dir: PathBuf,
    path: PathBuf,
    live_name: String,
}

impl Staging {
    fn new(dir: &Path) -> Result<Self, Error> {
        let mut bytes = [0; 8];
        random(&mut bytes)?;
        let mut suffix = String::new();
        for byte in bytes {
            // Writing to a String cannot fail.
            let _ = write!(suffix, "{byte:02x}");
        }
        let path = dir.join(format!("{STAGING}{suffix}"));
        fs::create_dir(&path)?;
        reach("staging-created");
        Ok(Self {
            dir: dir.to_owned(),
            path,
            live_name: format!("{LIVE}{suffix}"),
        })
    }

    /// Makes this the live generation and returns where it now is. Everything in it must have
    /// been written, synced and closed.
    fn publish(&self) -> Result<PathBuf, Error> {
        // Raw bytes: a damaged pointer must not stand in the way of a restore.
        let previous = read_current(&self.dir)?;
        write_current(&self.dir, self.live_name.as_bytes())?;
        reach("pointer-written");
        match finish(&self.dir, &self.live_name) {
            Ok(path) => {
                reach("renamed");
                Ok(path)
            }
            Err(error) => {
                // A failed call must not take effect later. If undoing fails too, the next
                // open finishes the publication, and the caller has to be told so.
                let undone = match previous {
                    Some(name) => write_current(&self.dir, &name),
                    None => fs::remove_file(self.dir.join(CURRENT)).map_err(Error::from),
                };
                Err(match undone {
                    Ok(()) => error,
                    Err(_) => Error::PublicationPending,
                })
            }
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let unpublished = matches!(
            read_current(&self.dir),
            Ok(current) if current.as_deref() != Some(self.live_name.as_bytes())
        );
        if unpublished {
            // Only what this value made. A leftover is harmless.
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn read_current(dir: &Path) -> Result<Option<Vec<u8>>, Error> {
    match fs::read(dir.join(CURRENT)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn write_current(dir: &Path, bytes: &[u8]) -> Result<(), Error> {
    let temporary = dir.join("CURRENT.new");
    write_durably(&temporary, bytes)?;
    reach("pointer-temporary");
    rename(&temporary, &dir.join(CURRENT))
}

/// The random part of a generation directory's name, if `name` is exactly `prefix` and that.
fn suffix<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    name.strip_prefix(prefix).filter(|suffix| {
        suffix.len() == 16
            && suffix
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// Removes generations that were never finished. Call only with the profile lock held, after
/// the live generation named by `CURRENT` has opened. Best effort: a leftover does no harm.
fn remove_unfinished(dir: &Path, live: &Path) {
    let live_name = live.file_name().and_then(|name| name.to_str());
    let Some(live_suffix) = live_name.and_then(|name| suffix(name, LIVE)) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let unfinished = entry
            .file_name()
            .to_str()
            .and_then(|name| suffix(name, STAGING))
            .is_some_and(|suffix| suffix != live_suffix);
        // `file_type` does not follow links.
        if unfinished && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            reach("cleanup-next");
            let _ = fs::remove_dir_all(entry.path());
            reach("cleanup-removed");
        }
    }
}

/// `fs::rename`, retried while another program, such as an antivirus scanner, is in the way.
fn rename(from: &Path, to: &Path) -> Result<(), Error> {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
    const TRANSIENT: [i32; 3] = [5, 32, 33];
    for wait in RENAME_RETRIES_MS {
        match fs::rename(from, to) {
            Err(error) if error.raw_os_error().is_some_and(|c| TRANSIENT.contains(&c)) => {
                reach("rename-refused");
                thread::sleep(Duration::from_millis(wait));
            }
            result => return Ok(result?),
        }
    }
    Ok(fs::rename(from, to)?)
}

/// Gives the generation that `CURRENT` names its final directory name, if that is still to do.
fn finish(dir: &Path, live_name: &str) -> Result<PathBuf, Error> {
    let live = dir.join(live_name);
    let staging = dir.join(live_name.replacen(LIVE, STAGING, 1));
    if !live.try_exists()? && staging.try_exists()? {
        rename(&staging, &live)?;
    }
    Ok(live)
}

fn lock(dir: &Path) -> Result<File, Error> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("LOCK"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::InUse),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn lock_existing(dir: &Path) -> Result<(File, PathBuf), Error> {
    if !dir.join(CURRENT).try_exists()? {
        let orphaned = dir.try_exists()? && holds_generations(dir)?;
        return Err(if orphaned {
            Error::OrphanedData
        } else {
            Error::NotFound
        });
    }
    let lock = lock(dir)?;
    let pointer = fs::read(dir.join(CURRENT))?;
    // The name becomes part of a path, so nothing but a generation name is accepted.
    let name = std::str::from_utf8(&pointer)
        .ok()
        .filter(|name| suffix(name, LIVE).is_some())
        .ok_or(Error::DamagedPointer)?;
    let generation = finish(dir, name)?;
    Ok((lock, generation))
}

/// Opens the live database. If this build changes its schema, a copy is made first, because an
/// older Qne could not read it afterwards (ADR-0018). Only the newest copy is kept.
fn open_database(
    dir: &Path,
    generation: &Path,
    key: &DatabaseKey,
    schemas: &[Schema],
) -> Result<Database, Error> {
    let path = generation.join(DATABASE);
    Database::open_after(&path, key, &with_profile(schemas), |connection| {
        let unfinished = dir.join("before-update.new");
        let finished = dir.join(BEFORE_UPDATE);
        remove_if_there(&unfinished)?;
        fs::create_dir(&unfinished)?;
        let database = unfinished.join(DATABASE);
        copy(connection, key, &database)?;
        File::options().write(true).open(&database)?.sync_all()?;
        for name in [OS_KEY, RECOVERY] {
            // Either of them opens it, and one may be missing.
            if let Ok(bytes) = fs::read(generation.join(name)) {
                write_durably(&unfinished.join(name), &bytes)?;
            }
        }
        remove_if_there(&finished)?;
        rename(&unfinished, &finished)
    })
}

fn remove_if_there(directory: &Path) -> Result<(), Error> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Returns the key and the very bytes that yielded it.
fn open_envelope(dir: &Path, passphrase: &str) -> Result<(DatabaseKey, Vec<u8>), Error> {
    let bytes = fs::read(dir.join(RECOVERY)).map_err(|_| Error::NotFound)?;
    let key = RecoveryEnvelope::from_bytes(&bytes)?.open(passphrase)?;
    Ok((key, bytes))
}

fn with_profile(schemas: &[Schema]) -> Vec<Schema> {
    [&[PROFILE_SCHEMA], schemas].concat()
}

fn holds_generations(dir: &Path) -> Result<bool, Error> {
    for entry in fs::read_dir(dir)? {
        if entry?.file_name().to_string_lossy().starts_with(LIVE) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn write_durably(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
