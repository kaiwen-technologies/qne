//! What modules store, in the encrypted database of the profile (ADR-0013).
//!
//! Every function takes the module, so a caller has to know whose data it touches. The host takes
//! it from the opening that a message came from, never from the message.
//!
//! Functions that change something expect to run inside [`qne_storage::Database::write`], which
//! makes each of them happen completely or not at all.

use std::collections::BTreeMap;

use qne_core::ModuleId;
use qne_storage::Schema;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

mod backup;

pub use backup::{Backup, Origin, describe, description, forget_description};

/// Pass this to the database so the tables exist.
pub const SCHEMA: Schema = Schema {
    owner: "module-data",
    migrations: &[include_str!("schema_v1.sql"), include_str!("schema_v2.sql")],
};

pub const MAX_KEY_LENGTH: usize = 200;
/// Of one answer of [`page`], except that one item always fits.
const PAGE_BYTES: usize = 512 * 1024;
const PAGE_ITEMS: usize = 1000;

/// What one module may store. Snapshots do not count, because the module does not make them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub items: i64,
    /// Of keys and values, in UTF-8.
    pub bytes: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            items: 100_000,
            bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub items: i64,
    pub bytes: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    /// Ordered by key.
    pub items: Vec<(String, String)>,
    /// Whether there are more after the last one.
    pub more: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(qne_storage::Error),
    #[error(transparent)]
    Sqlite(rusqlite::Error),
    #[error("keys have 1 to {MAX_KEY_LENGTH} letters, digits or . _ : / -")]
    InvalidKey,
    /// Of the module, or of the disk.
    #[error("there is no room for this")]
    Full,
}

/// Where an error of the commit arrives.
impl From<qne_storage::Error> for Error {
    fn from(error: qne_storage::Error) -> Self {
        match error {
            qne_storage::Error::Sqlite(error) => error.into(),
            error => Self::Storage(error),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DiskFull) => Self::Full,
            _ => Self::Sqlite(error),
        }
    }
}

/// ASCII only, so that everybody orders and compares keys in the same way.
fn is_key_text(text: &str) -> bool {
    text.len() <= MAX_KEY_LENGTH
        && (text.bytes()).all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

/// Whether a module may use this as a key.
pub fn check_key(key: &str) -> Result<(), Error> {
    if !key.is_empty() && is_key_text(key) {
        Ok(())
    } else {
        Err(Error::InvalidKey)
    }
}

pub fn get(connection: &Connection, module: &ModuleId, key: &str) -> Result<Option<String>, Error> {
    check_key(key)?;
    let sql = "SELECT value FROM module_item WHERE module = ?1 AND key = ?2";
    Ok(connection
        .prepare_cached(sql)?
        .query_row([module.as_str(), key], |row| row.get(0))
        .optional()?)
}

/// The items whose keys start with `prefix`, and come after `after` if it is given.
pub fn page(
    connection: &Connection,
    module: &ModuleId,
    prefix: &str,
    after: Option<&str>,
) -> Result<Page, Error> {
    if !is_key_text(prefix) || !after.is_none_or(is_key_text) {
        return Err(Error::InvalidKey);
    }
    // One lower bound, because SQLite would look for only one of two and read all rows up to the
    // other. No key is empty, and a key after `prefix` that equals it is found by `>=`.
    let (sql, start) = match after {
        Some(after) if after >= prefix => (
            "SELECT key, value FROM module_item
             WHERE module = ?1 AND key > ?2 AND key < ?3 ORDER BY key",
            after,
        ),
        _ => (
            "SELECT key, value FROM module_item
             WHERE module = ?1 AND key >= ?2 AND key < ?3 ORDER BY key",
            prefix,
        ),
    };
    let mut statement = connection.prepare_cached(sql)?;
    // Greater than every character of a key.
    let end = format!("{prefix}\u{7f}");
    let mut rows = statement.query([module.as_str(), start, &end])?;
    let mut items = Vec::new();
    let mut bytes = 0;
    while let Some(row) = rows.next()? {
        let (key, value): (String, String) = (row.get(0)?, row.get(1)?);
        bytes += key.len() + value.len();
        if !items.is_empty() && (bytes > PAGE_BYTES || items.len() == PAGE_ITEMS) {
            return Ok(Page { items, more: true });
        }
        items.push((key, value));
    }
    Ok(Page { items, more: false })
}

/// Sets every key to its value, or removes it if it has none. A module can always remove, even if
/// it is over a limit.
pub fn write(
    transaction: &Transaction<'_>,
    module: &ModuleId,
    changes: &BTreeMap<String, Option<String>>,
    limits: Limits,
) -> Result<(), Error> {
    let before = usage(transaction, module)?;
    let Usage {
        mut items,
        mut bytes,
    } = before;
    let id = module.as_str();
    for (key, value) in changes {
        check_key(key)?;
        let size = |value: i64| key.len() as i64 + value;
        let old: Option<i64> = transaction
            .prepare_cached(
                "SELECT octet_length(value) FROM module_item WHERE module = ?1 AND key = ?2",
            )?
            .query_row([id, key], |row| row.get(0))
            .optional()?;
        if let Some(old) = old {
            items -= 1;
            bytes -= size(old);
        }
        if let Some(value) = value {
            items += 1;
            bytes += size(value.len() as i64);
            transaction
                .prepare_cached(
                    "INSERT INTO module_item (module, key, value) VALUES (?1, ?2, ?3)
                     ON CONFLICT (module, key) DO UPDATE SET value = excluded.value",
                )?
                .execute([id, key, value])?;
        } else if old.is_some() {
            transaction
                .prepare_cached("DELETE FROM module_item WHERE module = ?1 AND key = ?2")?
                .execute([id, key])?;
        }
    }
    let over = |now, before, limit| now > limit && now > before;
    if over(items, before.items, limits.items) || over(bytes, before.bytes, limits.bytes) {
        return Err(Error::Full);
    }
    set_usage(transaction, module, items, bytes)
}

pub fn usage(connection: &Connection, module: &ModuleId) -> Result<Usage, Error> {
    let sql = "SELECT items, bytes FROM module_usage WHERE module = ?1";
    let found = connection
        .prepare_cached(sql)?
        .query_row([module.as_str()], |row| {
            Ok(Usage {
                items: row.get(0)?,
                bytes: row.get(1)?,
            })
        })
        .optional()?;
    Ok(found.unwrap_or_default())
}

/// The modules that have data or a snapshot of it, whether or not they are installed. The size
/// includes the snapshots.
pub fn stored(connection: &Connection) -> Result<BTreeMap<ModuleId, i64>, Error> {
    let mut statement = connection.prepare(
        "SELECT module, sum(bytes) FROM (
             SELECT module, bytes FROM module_usage
             UNION ALL SELECT module, bytes FROM module_snapshot WHERE items > 0
         ) GROUP BY module",
    )?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?;
    let mut stored = BTreeMap::new();
    for row in rows {
        let (module, bytes) = row?;
        // Only IDs were ever written here.
        if let Ok(module) = ModuleId::try_from(module) {
            stored.insert(module, bytes);
        }
    }
    Ok(stored)
}

/// Removes what the module stored. Its snapshots stay.
pub fn erase(transaction: &Transaction<'_>, module: &ModuleId) -> Result<(), Error> {
    let id = [module.as_str()];
    transaction.execute("DELETE FROM module_item WHERE module = ?1", id)?;
    transaction.execute("DELETE FROM module_usage WHERE module = ?1", id)?;
    Ok(())
}

/// The numbers of the module's snapshots.
pub fn snapshots(connection: &Connection, module: &ModuleId) -> Result<Vec<u64>, Error> {
    let sql = "SELECT number FROM module_snapshot WHERE module = ?1 ORDER BY number";
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([module.as_str()], |row| {
        Ok(row.get::<_, i64>(0)?.unsigned_abs())
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Copies the module's data, replacing an earlier snapshot with this number.
pub fn preserve(
    transaction: &Transaction<'_>,
    module: &ModuleId,
    number: u64,
) -> Result<(), Error> {
    discard(transaction, module, number)?;
    let Usage { items, bytes } = usage(transaction, module)?;
    transaction.execute(
        "INSERT INTO module_snapshot (module, number, items, bytes) VALUES (?1, ?2, ?3, ?4)",
        params![module.as_str(), signed(number), items, bytes],
    )?;
    transaction.execute(
        "INSERT INTO module_snapshot_item (module, number, key, value)
         SELECT module, ?2, key, value FROM module_item WHERE module = ?1",
        params![module.as_str(), signed(number)],
    )?;
    Ok(())
}

/// Puts a snapshot back and keeps it. Returns whether there is one; if not, nothing changes.
pub fn restore(
    transaction: &Transaction<'_>,
    module: &ModuleId,
    number: u64,
) -> Result<bool, Error> {
    let key = params![module.as_str(), signed(number)];
    let sql = "SELECT items, bytes FROM module_snapshot WHERE module = ?1 AND number = ?2";
    let found = transaction
        .query_row(sql, key, |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((items, bytes)) = found else {
        return Ok(false);
    };
    erase(transaction, module)?;
    transaction.execute(
        "INSERT INTO module_item (module, key, value)
         SELECT module, key, value FROM module_snapshot_item WHERE module = ?1 AND number = ?2",
        key,
    )?;
    set_usage(transaction, module, items, bytes)?;
    Ok(true)
}

/// Removes a snapshot, if there is one.
pub fn discard(transaction: &Transaction<'_>, module: &ModuleId, number: u64) -> Result<(), Error> {
    let key = params![module.as_str(), signed(number)];
    // The items first, so that this does not depend on foreign keys being on.
    for table in ["module_snapshot_item", "module_snapshot"] {
        let sql = format!("DELETE FROM {table} WHERE module = ?1 AND number = ?2");
        transaction.execute(&sql, key)?;
    }
    Ok(())
}

/// A module without items has no row, so that it does not count as having data.
fn set_usage(
    transaction: &Transaction<'_>,
    module: &ModuleId,
    items: i64,
    bytes: i64,
) -> Result<(), Error> {
    let id = module.as_str();
    if items == 0 {
        transaction.execute("DELETE FROM module_usage WHERE module = ?1", [id])?;
    } else {
        transaction.execute(
            "INSERT INTO module_usage (module, items, bytes) VALUES (?1, ?2, ?3)
             ON CONFLICT (module) DO UPDATE SET items = excluded.items, bytes = excluded.bytes",
            params![id, items, bytes],
        )?;
    }
    Ok(())
}

/// SQLite has no larger numbers. Snapshots are counted, or numbered by the clock, so far below.
fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
