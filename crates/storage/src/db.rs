use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use rusqlite::{
    Connection, OpenFlags, Transaction, TransactionBehavior,
    backup::{Backup, StepResult},
};

use crate::{DatabaseKey, Error};

/// Writes queued before [`Database::write`] blocks its caller.
const WRITE_QUEUE: usize = 64;
const READERS: usize = 4;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The migrations of one owner of tables, oldest first. Released entries are never edited or
/// removed: the number of entries applied is the schema version.
#[derive(Debug, Clone, Copy)]
pub struct Schema {
    pub owner: &'static str,
    pub migrations: &'static [&'static str],
}

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// An open encrypted database: one writer thread and a few read-only connections.
///
/// Calling [`Database::write`] from inside a write, or [`Database::read`] from inside a read,
/// can deadlock.
pub struct Database {
    jobs: Option<SyncSender<Job>>,
    writer: Option<JoinHandle<()>>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
    key: DatabaseKey,
}

impl Database {
    /// Creates a new database. Fails if the file exists.
    pub fn create(path: &Path, key: &DatabaseKey, schemas: &[Schema]) -> Result<Self, Error> {
        fs::File::create_new(path).map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => Error::AlreadyExists,
            _ => Error::Io(error),
        })?;
        Self::start(path, key, schemas, |_| Ok(()))
    }

    /// Opens an existing database. A missing file is an error, never a new database.
    pub fn open(path: &Path, key: &DatabaseKey, schemas: &[Schema]) -> Result<Self, Error> {
        Self::open_after(path, key, schemas, |_| Ok(()))
    }

    /// The same. `before` runs before an older schema is changed, and an error from it leaves the
    /// database as it is.
    pub(crate) fn open_after(
        path: &Path,
        key: &DatabaseKey,
        schemas: &[Schema],
        before: impl FnOnce(&Connection) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        // SQLite would treat an empty file as a new database.
        match fs::metadata(path) {
            Ok(metadata) if metadata.len() > 0 => Self::start(path, key, schemas, before),
            Ok(_) => Err(Error::KeyRejected),
            Err(_) => Err(Error::NotFound),
        }
    }

    fn start(
        path: &Path,
        key: &DatabaseKey,
        schemas: &[Schema],
        before: impl FnOnce(&Connection) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let mut writer = connect(path, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        check_versions(&writer, schemas)?;
        if is_older(&writer, schemas)? {
            before(&writer)?;
        }
        writer.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;",
        )?;
        migrate(&mut writer, schemas)?;

        let readers = (0..READERS)
            .map(|_| {
                let reader = connect(path, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                reader.execute_batch("PRAGMA query_only = ON;")?;
                Ok(Mutex::new(reader))
            })
            .collect::<Result<_, Error>>()?;

        let (jobs, queue) = sync_channel(WRITE_QUEUE);
        let writer = thread::Builder::new()
            .name("qne-db-writer".into())
            .spawn(move || run_writer(writer, queue))?;
        Ok(Self {
            jobs: Some(jobs),
            writer: Some(writer),
            readers,
            next_reader: AtomicUsize::new(0),
            key: key.clone(),
        })
    }

    /// Runs `operation` in an immediate transaction on the writer thread and commits it if it
    /// returns `Ok`. Blocks while the queue is full.
    pub fn write<T, E, F>(&self, operation: F) -> Result<T, E>
    where
        F: FnOnce(&mut Transaction<'_>) -> Result<T, E> + Send + 'static,
        T: Send + 'static,
        E: From<Error> + Send + 'static,
    {
        let (reply, result) = sync_channel(1);
        let job: Job = Box::new(move |connection| {
            let outcome = catch_unwind(AssertUnwindSafe(|| transact(connection, operation)))
                .unwrap_or_else(|_| Err(Error::WritePanicked.into()));
            // The caller blocks on the reply, so it is still listening.
            let _ = reply.send(outcome);
        });
        self.jobs
            .as_ref()
            .ok_or(Error::WriterStopped)?
            .send(job)
            .map_err(|_| Error::WriterStopped)?;
        result.recv().map_err(|_| Error::WriterStopped)?
    }

    /// Runs `operation` against one consistent snapshot on a read-only connection.
    pub fn read<T, E>(&self, operation: impl FnOnce(&Connection) -> Result<T, E>) -> Result<T, E>
    where
        E: From<Error>,
    {
        let index = self.next_reader.fetch_add(1, Ordering::Relaxed) % self.readers.len();
        // A panic in an earlier read rolled its transaction back, so the connection is usable.
        let connection = self.readers[index]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let snapshot = connection.unchecked_transaction().map_err(Error::from)?;
        operation(&snapshot)
    }

    /// Writes a consistent snapshot, encrypted with the same key, to a new file.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn snapshot(&self, destination: &Path) -> Result<(), Error> {
        let source = self.readers[0]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        copy(&source, &self.key, destination)
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // Closing the channel ends the writer after it drains the queue.
        drop(self.jobs.take());
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

fn run_writer(mut connection: Connection, queue: Receiver<Job>) {
    for job in queue {
        job(&mut connection);
    }
}

fn transact<T, E: From<Error>>(
    connection: &mut Connection,
    operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, E>,
) -> Result<T, E> {
    let mut transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(Error::from)?;
    let value = operation(&mut transaction)?;
    transaction.commit().map_err(Error::from)?;
    Ok(value)
}

/// Opens a connection and proves that the key reads the file.
pub(crate) fn connect(
    path: &Path,
    key: &DatabaseKey,
    flags: OpenFlags,
) -> Result<Connection, Error> {
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    connection.execute_batch(&key.pragma())?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    // Plain SQLite ignores `PRAGMA key` silently and would store everything in clear text.
    let version: Option<String> = connection
        .query_row("PRAGMA cipher_version", [], |row| row.get(0))
        .map_err(|_| Error::EncryptionUnavailable)?;
    if version.is_none_or(|version| version.is_empty()) {
        return Err(Error::EncryptionUnavailable);
    }
    connection
        .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
        .map_err(|error| match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::NotADatabase) => Error::KeyRejected,
            _ => Error::Sqlite(error),
        })?;
    Ok(connection)
}

/// Copies the database into one new, self-contained file, encrypted with `key`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn copy(
    source: &Connection,
    key: &DatabaseKey,
    destination: &Path,
) -> Result<(), Error> {
    fs::File::create_new(destination)?;
    let mut target = connect(destination, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // All pages in one step: a single read snapshot, which WAL writers do not block.
    let step = Backup::new(source, &mut target)?.step(-1)?;
    if step != StepResult::Done {
        return Err(Error::BackupBusy);
    }
    target.execute_batch("PRAGMA journal_mode = DELETE;")?;
    target.close().map_err(|(_, error)| error)?;
    Ok(())
}

/// Whether opening would change the schema of a database that already has one.
fn is_older(connection: &Connection, schemas: &[Schema]) -> Result<bool, Error> {
    if !connection.table_exists(None, "schema_version")? {
        return Ok(false);
    }
    for schema in schemas {
        let applied: u32 = connection.query_row(
            "SELECT coalesce(max(version), 0) FROM schema_version WHERE owner = ?1",
            [schema.owner],
            |row| row.get(0),
        )?;
        if (applied as usize) < schema.migrations.len() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Refuses a database written by a newer build, before anything is changed.
pub(crate) fn check_versions(connection: &Connection, schemas: &[Schema]) -> Result<(), Error> {
    if !connection.table_exists(None, "schema_version")? {
        return Ok(());
    }
    let mut statement = connection.prepare("SELECT owner, version FROM schema_version")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
    })?;
    for row in rows {
        let (owner, found) = row?;
        let supported = schemas
            .iter()
            .find(|schema| schema.owner == owner)
            .map_or(0, |schema| schema.migrations.len() as u32);
        if found > supported {
            return Err(Error::NewerSchema {
                owner,
                found,
                supported,
            });
        }
    }
    Ok(())
}

/// Applies every pending migration in one transaction: all of them or none.
///
/// Foreign keys are off meanwhile, so that rebuilding a parent table does not cascade into its
/// children. SQLite ignores that pragma inside a transaction, so it is set around it, and the
/// keys are checked before the commit.
fn migrate(connection: &mut Connection, schemas: &[Schema]) -> Result<(), Error> {
    connection.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let migrated = apply_pending(connection, schemas);
    connection.execute_batch("PRAGMA foreign_keys = ON;")?;
    migrated
}

fn apply_pending(connection: &mut Connection, schemas: &[Schema]) -> Result<(), Error> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
             owner TEXT PRIMARY KEY,
             version INTEGER NOT NULL
         ) STRICT;",
    )?;
    // Another process may have migrated since the first check.
    check_versions(&transaction, schemas)?;
    let mut migrated = false;
    for schema in schemas {
        let applied: u32 = transaction.query_row(
            "SELECT coalesce(max(version), 0) FROM schema_version WHERE owner = ?1",
            [schema.owner],
            |row| row.get(0),
        )?;
        let pending = schema
            .migrations
            .get(applied as usize..)
            .unwrap_or_default();
        // Nothing is written, and nothing synced, when the schema is current.
        if pending.is_empty() {
            continue;
        }
        migrated = true;
        for migration in pending {
            transaction.execute_batch(migration)?;
        }
        transaction.execute(
            "INSERT INTO schema_version (owner, version) VALUES (?1, ?2)
             ON CONFLICT (owner) DO UPDATE SET version = excluded.version",
            (schema.owner, schema.migrations.len() as u32),
        )?;
    }
    if migrated && has_rows(&transaction, "PRAGMA foreign_key_check")? {
        return Err(Error::ForeignKeyViolation);
    }
    transaction.commit()?;
    Ok(())
}

/// Every page authenticates, the structure is sound and no foreign key dangles.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn verify(connection: &Connection) -> Result<(), Error> {
    let intact = !has_rows(connection, "PRAGMA cipher_integrity_check")?
        && connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?
            == "ok"
        && !has_rows(connection, "PRAGMA foreign_key_check")?;
    if intact {
        Ok(())
    } else {
        Err(Error::IntegrityCheckFailed)
    }
}

fn has_rows(connection: &Connection, sql: &str) -> Result<bool, rusqlite::Error> {
    connection.prepare(sql)?.exists([])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ONE: Schema = Schema {
        owner: "t",
        migrations: &["CREATE TABLE item (body BLOB) STRICT;"],
    };

    /// Another process can migrate between the first version check and the transaction.
    #[test]
    fn migration_rechecks_versions_inside_its_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let key = DatabaseKey::generate().unwrap();
        drop(Database::create(&path, &key, &[ONE]).unwrap());
        let mut connection = connect(&path, &key, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
        let older = Schema {
            owner: "t",
            migrations: &[],
        };
        assert!(matches!(
            migrate(&mut connection, &[older]),
            Err(Error::NewerSchema { .. })
        ));
    }

    /// Damage in a free page, which `integrity_check` never reads.
    #[test]
    fn verification_authenticates_pages_that_hold_no_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let key = DatabaseKey::generate().unwrap();
        let database = Database::create(&path, &key, &[ONE]).unwrap();
        database
            .write(|tx| {
                for _ in 0..50 {
                    tx.execute("INSERT INTO item VALUES (zeroblob(3000))", [])?;
                }
                Ok::<_, Error>(())
            })
            .unwrap();
        database
            .write(|tx| {
                tx.execute("DELETE FROM item", [])?;
                Ok::<_, Error>(())
            })
            .unwrap();
        drop(database);

        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        fs::write(&path, bytes).unwrap();

        let connection = connect(&path, &key, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
        let structure: String = connection
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(structure, "ok", "the damaged page must be a free one");
        assert!(matches!(
            verify(&connection),
            Err(Error::IntegrityCheckFailed)
        ));
    }
}
