//! One profile directory:
//!
//! ```text
//! LOCK               held while the profile is open
//! CURRENT            name of the live generation
//! gen-<random>/      qne.db, key.dpapi, key.recovery
//! new-<random>/      a generation being built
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

use std::{
    fmt::Write as _,
    fs::{self, File, TryLockError},
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use rusqlite::OpenFlags;

use crate::{
    Database, DatabaseKey, Error, Schema,
    db::{check_versions, connect, verify},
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

pub struct Profile {
    database: Database,
    generation: PathBuf,
    // Declared last so the database closes before the lock is released.
    _lock: File,
}

impl Profile {
    /// Creates a profile with a new random key, protected for the current Windows user and
    /// recoverable with `passphrase`.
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
            generation,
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
        let database = Database::open(&generation.join(DATABASE), &key, &with_profile(schemas))?;
        Ok(Self {
            database,
            generation,
            _lock: lock,
        })
    }

    /// Opens with the recovery passphrase and protects the key for this Windows user again.
    pub fn recover(dir: &Path, passphrase: &str, schemas: &[Schema]) -> Result<Self, Error> {
        let (lock, generation) = lock_existing(dir)?;
        let (key, _) = open_envelope(&generation, passphrase)?;
        let database = Database::open(&generation.join(DATABASE), &key, &with_profile(schemas))?;
        let temporary = generation.join("key.dpapi.new");
        write_durably(&temporary, &dpapi::protect(key.as_bytes())?)?;
        fs::rename(temporary, generation.join(OS_KEY))?;
        Ok(Self {
            database,
            generation,
            _lock: lock,
        })
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    /// Whether `key.recovery` is what was written when the profile was made. When it is not,
    /// the passphrase can no longer be relied on: call [`Profile::repair_recovery`].
    pub fn recovery_intact(&self) -> Result<bool, Error> {
        Ok(self.intact_envelope()?.is_some())
    }

    /// Rewrites `key.recovery` from the copy in the database. The passphrase stays the same.
    pub fn repair_recovery(&self) -> Result<(), Error> {
        let temporary = self.generation.join("key.recovery.new");
        write_durably(&temporary, &self.envelope_copy()?)?;
        fs::rename(temporary, self.generation.join(RECOVERY))?;
        Ok(())
    }

    /// Writes a backup into a new directory: an encrypted snapshot and the recovery envelope.
    /// Restoring it needs the passphrase, not this machine. A directory without the envelope is
    /// an unfinished backup. Fails with [`Error::RecoveryDamaged`], writing nothing, if the
    /// envelope is damaged: such a backup could not be restored.
    pub fn backup(&self, destination: &Path) -> Result<(), Error> {
        let envelope = self.intact_envelope()?.ok_or(Error::RecoveryDamaged)?;
        fs::create_dir(destination)?;
        self.database.snapshot(&destination.join(DATABASE))?;
        write_durably(&destination.join(RECOVERY), &envelope)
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
            _lock: lock,
        };
        let generation = &staged.staging.path;
        let database = generation.join(DATABASE);
        fs::copy(backup.join(DATABASE), &database)?;
        write_durably(&generation.join(RECOVERY), &envelope)?;
        reach("copied");
        {
            let connection = connect(&database, &key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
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
    // Declared last so the staged copy is removed while the lock is held.
    _lock: File,
}

impl StagedRestore {
    /// Makes the restored data live. The replaced generation stays on disk. On an error the
    /// previous data stays live.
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
        let previous = read_current(&self.dir)?;
        write_current(&self.dir, &self.live_name)?;
        reach("pointer-written");
        match finish(&self.dir, &self.live_name) {
            Ok(path) => {
                reach("renamed");
                Ok(path)
            }
            Err(error) => {
                // A failed call must not take effect later. If undoing fails too, the next
                // open finishes the publication, which is still consistent.
                let _ = match previous {
                    Some(name) => write_current(&self.dir, &name),
                    None => fs::remove_file(self.dir.join(CURRENT)).map_err(Error::from),
                };
                Err(error)
            }
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let unpublished = matches!(
            read_current(&self.dir),
            Ok(current) if current.as_ref() != Some(&self.live_name)
        );
        if unpublished {
            // Only what this value made. A leftover is harmless.
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn read_current(dir: &Path) -> Result<Option<String>, Error> {
    match fs::read_to_string(dir.join(CURRENT)) {
        Ok(name) => Ok(Some(name)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn write_current(dir: &Path, name: &str) -> Result<(), Error> {
    let temporary = dir.join("CURRENT.new");
    write_durably(&temporary, name.as_bytes())?;
    reach("pointer-temporary");
    fs::rename(temporary, dir.join(CURRENT))?;
    Ok(())
}

/// Gives the generation that `CURRENT` names its final directory name, if that is still to do.
fn finish(dir: &Path, live_name: &str) -> Result<PathBuf, Error> {
    let live = dir.join(live_name);
    let staging = dir.join(live_name.replacen(LIVE, STAGING, 1));
    if !live.try_exists()? && staging.try_exists()? {
        fs::rename(staging, &live)?;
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
        return Err(Error::NotFound);
    }
    let lock = lock(dir)?;
    let name = fs::read_to_string(dir.join(CURRENT))?;
    let generation = finish(dir, &name)?;
    Ok((lock, generation))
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
