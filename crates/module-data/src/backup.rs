//! What a backup says about the data in it (ADR-0014). Which version wrote the data of a module is
//! recorded outside the database, so a backup has to carry it.

use std::collections::{BTreeMap, BTreeSet};

use qne_core::ModuleId;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use crate::{Error, stored};

/// The version that data belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub publisher: String,
    pub version: String,
    pub data_schema: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Backup {
    /// Milliseconds since 1970.
    pub made: i64,
    /// Every module with data, and `others`. None if nobody knows what wrote it.
    pub modules: BTreeMap<ModuleId, Option<Origin>>,
}

/// Turns a copy of the database into a backup. Snapshots are for undoing an update on the computer
/// where it was made, so they are left out. What an earlier backup said stays if nothing newer is
/// known.
pub fn describe(
    transaction: &Transaction<'_>,
    made: i64,
    origins: &BTreeMap<ModuleId, Origin>,
) -> Result<(), Error> {
    transaction.execute("DELETE FROM module_snapshot_item", [])?;
    transaction.execute("DELETE FROM module_snapshot", [])?;
    transaction.execute(
        "INSERT OR REPLACE INTO module_backup (id, made) VALUES (1, ?1)",
        [made],
    )?;
    for (module, origin) in origins {
        transaction.execute(
            "INSERT OR REPLACE INTO module_origin (module, publisher, version, data_schema)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                module.as_str(),
                origin.publisher,
                origin.version,
                origin.data_schema
            ],
        )?;
    }
    Ok(())
}

/// None if this is neither a backup nor restored from one a moment ago. `others` have something
/// elsewhere in the profile.
pub fn description(
    connection: &Connection,
    others: BTreeSet<ModuleId>,
) -> Result<Option<Backup>, Error> {
    let made = connection
        .query_row("SELECT made FROM module_backup", [], |row| row.get(0))
        .optional()?;
    let Some(made) = made else {
        return Ok(None);
    };
    let sql = "SELECT publisher, version, data_schema FROM module_origin WHERE module = ?1";
    let mut statement = connection.prepare(sql)?;
    let mut modules = BTreeMap::new();
    let stored = stored(connection)?.into_keys();
    for module in stored.chain(others).collect::<BTreeSet<_>>() {
        let origin = statement
            .query_row([module.as_str()], |row| {
                Ok(Origin {
                    publisher: row.get(0)?,
                    version: row.get(1)?,
                    data_schema: row.get(2)?,
                })
            })
            .optional()?;
        modules.insert(module, origin);
    }
    Ok(Some(Backup { made, modules }))
}

/// Once the records outside the database say the same.
pub fn forget_description(transaction: &Transaction<'_>) -> Result<(), Error> {
    transaction.execute("DELETE FROM module_origin", [])?;
    transaction.execute("DELETE FROM module_backup", [])?;
    Ok(())
}
