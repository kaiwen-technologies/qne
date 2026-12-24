//! One profile directory:
//!
//! ```text
//! LOCK               held while the profile is open
//! CURRENT            name of the live generation
//! gen-<random>/      qne.db, key.dpapi, key.recovery
//! ```
//!
//! The database keeps a copy of the recovery envelope, so that a damaged `key.recovery` is
//! detected and can be rewritten.
//!
//! A generation is complete and verified before `CURRENT` is replaced to point at it, so creation
//! and restore switch with a single rename. Superseded generations are kept.

use std::{
    fmt::Write as _,
    fs::{self, File, TryLockError},
    io::Write as _,
    path::{Path, PathBuf},
};

use rusqlite::OpenFlags;

use crate::{
    Database, DatabaseKey, Error, RecoveryEnvelope, Schema,
    db::{check_versions, connect, verify},
    dpapi,
    key::random,
};

const CURRENT: &str = "CURRENT";
const DATABASE: &str = "qne.db";
const OS_KEY: &str = "key.dpapi";
const RECOVERY: &str = "key.recovery";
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
        let generation = new_generation(dir)?;
        match Self::fill(dir, &generation, &key, envelope, schemas) {
            Ok(database) => Ok(Self {
                database,
                generation,
                _lock: lock,
            }),
            Err(error) => {
                // Only what this call made; left behind it would block the next attempt.
                let _ = fs::remove_dir_all(&generation);
                Err(error)
            }
        }
    }

    /// Writes a new generation and makes it live.
    fn fill(
        dir: &Path,
        generation: &Path,
        key: &DatabaseKey,
        envelope: Vec<u8>,
        schemas: &[Schema],
    ) -> Result<Database, Error> {
        write_durably(&generation.join(RECOVERY), &envelope)?;
        write_durably(&generation.join(OS_KEY), &dpapi::protect(key.as_bytes())?)?;
        let database = Database::create(&generation.join(DATABASE), key, &with_profile(schemas))?;
        database.write(move |tx| {
            tx.execute(
                "INSERT INTO recovery_envelope (id, envelope) VALUES (1, ?1)",
                [envelope],
            )?;
            Ok::<_, Error>(())
        })?;
        publish(dir, generation)?;
        Ok(database)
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
        let generation = new_generation(dir)?;
        let staged = StagedRestore {
            dir: dir.to_owned(),
            generation,
            activated: false,
            _lock: lock,
        };
        let database = staged.generation.join(DATABASE);
        fs::copy(backup.join(DATABASE), &database)?;
        write_durably(&staged.generation.join(RECOVERY), &envelope)?;
        {
            let connection = connect(&database, &key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            check_versions(&connection, &with_profile(schemas))?;
            verify(&connection)?;
        }
        File::options().write(true).open(&database)?.sync_all()?;
        write_durably(
            &staged.generation.join(OS_KEY),
            &dpapi::protect(key.as_bytes())?,
        )?;
        Ok(staged)
    }
}

/// A verified restore that is not yet live. Dropping it discards the staged copy.
pub struct StagedRestore {
    dir: PathBuf,
    generation: PathBuf,
    activated: bool,
    _lock: File,
}

impl StagedRestore {
    /// Makes the restored data live. The replaced generation stays on disk.
    pub fn activate(mut self) -> Result<(), Error> {
        publish(&self.dir, &self.generation)?;
        self.activated = true;
        Ok(())
    }
}

impl Drop for StagedRestore {
    fn drop(&mut self) {
        if !self.activated {
            // Only the copy made by `stage_restore`. A leftover is harmless.
            let _ = fs::remove_dir_all(&self.generation);
        }
    }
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
    Ok((lock, dir.join(name)))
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
        if entry?.file_name().to_string_lossy().starts_with("gen-") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn new_generation(dir: &Path) -> Result<PathBuf, Error> {
    let mut bytes = [0; 8];
    random(&mut bytes)?;
    let mut name = String::from("gen-");
    for byte in bytes {
        // Writing to a String cannot fail.
        let _ = write!(name, "{byte:02x}");
    }
    let path = dir.join(name);
    fs::create_dir(&path)?;
    Ok(path)
}

fn publish(dir: &Path, generation: &Path) -> Result<(), Error> {
    let name = generation
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Error::NotFound)?;
    let temporary = dir.join("CURRENT.new");
    write_durably(&temporary, name.as_bytes())?;
    fs::rename(temporary, dir.join(CURRENT))?;
    Ok(())
}

fn write_durably(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
