//! What modules asked the host to do later (ADR-0015), in the encrypted database of the profile. A
//! module only describes the work: it never runs in the background itself.
//!
//! The jobs refer to the rows here, because a job must not carry content. Every function takes the
//! module from the caller, who knows it from the opening that a message came from.
//!
//! Functions that change something expect to run inside [`qne_storage::Database::write`].

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use qne_core::ModuleId;
use qne_jobs::{Clock, JobId, JobState, NewJob};
use qne_storage::Schema;
use rusqlite::{Connection, OptionalExtension as _, Row, Transaction, params};

/// Pass this to the database so the tables exist, after [`qne_jobs::SCHEMA`].
pub const SCHEMA: Schema = Schema {
    owner: "background",
    migrations: &[include_str!("schema_v1.sql")],
};

/// The types of the jobs. Their `payload_ref` is the number of the row.
pub const NOTIFY: &str = "notify";
pub const FETCH: &str = "fetch";

/// Of one module.
pub const MAX_SCHEDULED: i64 = 1000;
/// Shown ones of one module that are kept. With more, it can add none until the user removes some or
/// they are old enough.
pub const MAX_SHOWN: i64 = 5000;
pub const MAX_FETCHES: i64 = 100;
/// In Unicode characters.
pub const MAX_TITLE: usize = 100;
pub const MAX_BODY: usize = 500;
/// How often a request is tried. The waits grow to five minutes, so this takes about four hours.
const FETCH_ATTEMPTS: u32 = 50;
/// A notification that is later than this was missed: Qne or the module was off.
const LATE: Duration = Duration::from_secs(60);
/// So that removing old ones never holds up others for long.
const PURGE_STEP: u32 = 200;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Jobs(#[from] qne_jobs::Error),
    #[error(transparent)]
    Storage(#[from] qne_storage::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("the module has too many of these")]
    Full,
    #[error("a title or text is empty or too long")]
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNotification {
    pub key: Option<String>,
    pub title: String,
    pub body: String,
    /// Now if there is none, or if it has passed.
    pub at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Notification {
    pub id: i64,
    pub module: String,
    pub title: String,
    pub body: String,
    pub shown: i64,
    pub missed: bool,
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFetch {
    /// Where the answer goes in the module's storage.
    pub key: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetch {
    pub module: String,
    pub key: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
}

/// Schedules a notification, replacing a scheduled one with the same key.
pub fn notify(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    module: &ModuleId,
    new: &NewNotification,
) -> Result<(), Error> {
    let fits = |text: &str, most| text.chars().count() <= most;
    if new.title.trim().is_empty() || !fits(&new.title, MAX_TITLE) || !fits(&new.body, MAX_BODY) {
        return Err(Error::Invalid);
    }
    if let Some(key) = &new.key {
        cancel_notification(tx, module, key)?;
    }
    let id = module.as_str();
    let count = |state: &str| -> rusqlite::Result<i64> {
        let sql = format!("SELECT count(*) FROM notification WHERE module = ?1 AND shown {state}");
        tx.query_row(&sql, [id], |row| row.get(0))
    };
    if count("IS NULL")? >= MAX_SCHEDULED || count("IS NOT NULL")? >= MAX_SHOWN {
        return Err(Error::Full);
    }
    let due = new.at.unwrap_or(0).max(clock.now_ms());
    tx.execute(
        "INSERT INTO notification (module, key, title, body, due, job)
         VALUES (?1, ?2, ?3, ?4, ?5, 0)",
        params![id, new.key, new.title, new.body, due],
    )?;
    let row = tx.last_insert_rowid();
    // Before requests, which can take long.
    let job = enqueue(tx, clock, module, NOTIFY, row, due, 1, 20)?;
    tx.execute(
        "UPDATE notification SET job = ?2 WHERE id = ?1",
        params![row, job],
    )?;
    Ok(())
}

/// Removes a scheduled notification, if there is one. One that was shown stays.
pub fn cancel_notification(
    tx: &Transaction<'_>,
    module: &ModuleId,
    key: &str,
) -> Result<(), Error> {
    let sql = "DELETE FROM notification WHERE module = ?1 AND key = ?2 AND shown IS NULL
         RETURNING job";
    let job = (tx.query_row(sql, [module.as_str(), key], |row| row.get(0))).optional()?;
    remove(tx, job)
}

/// Marks a scheduled notification as shown and returns it. None if it was cancelled or this has
/// already happened.
pub fn show(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    id: i64,
) -> Result<Option<Notification>, qne_jobs::Error> {
    let now = clock.now_ms();
    let late = i64::try_from(LATE.as_millis()).unwrap_or(i64::MAX);
    let sql = format!(
        "UPDATE notification SET shown = ?2, missed = ?2 - due > ?3
         WHERE id = ?1 AND shown IS NULL RETURNING {COLUMNS}"
    );
    Ok(tx
        .query_row(&sql, [id, now, late], notification)
        .optional()?)
}

const COLUMNS: &str = "id, module, title, body, shown, missed, read";

fn notification(row: &Row<'_>) -> rusqlite::Result<Notification> {
    Ok(Notification {
        id: row.get(0)?,
        module: row.get(1)?,
        title: row.get(2)?,
        body: row.get(3)?,
        shown: row.get(4)?,
        missed: row.get(5)?,
        read: row.get(6)?,
    })
}

/// The newest shown notifications first.
pub fn shown(connection: &Connection, limit: u32) -> Result<Vec<Notification>, Error> {
    let sql = format!(
        "SELECT {COLUMNS} FROM notification WHERE shown IS NOT NULL
         ORDER BY shown DESC, id DESC LIMIT ?1"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([limit], notification)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn unread(connection: &Connection) -> Result<i64, Error> {
    let sql = "SELECT count(*) FROM notification WHERE shown IS NOT NULL AND read = 0";
    Ok(connection.query_row(sql, [], |row| row.get(0))?)
}

/// Marks what was shown up to the notification `last`, so that one that came later stays unread.
pub fn mark_read(tx: &Transaction<'_>, last: i64) -> Result<(), Error> {
    tx.execute(
        "UPDATE notification SET read = 1 WHERE shown IS NOT NULL AND read = 0
             AND (shown, id) <= (SELECT shown, id FROM notification WHERE id = ?1)",
        [last],
    )?;
    Ok(())
}

/// Removes one shown notification, or all of them up to it.
pub fn remove_shown(tx: &Transaction<'_>, id: i64, earlier: bool) -> Result<(), Error> {
    let sql = if earlier {
        "DELETE FROM notification WHERE shown IS NOT NULL
             AND (shown, id) <= (SELECT shown, id FROM notification WHERE id = ?1)"
    } else {
        "DELETE FROM notification WHERE shown IS NOT NULL AND id = ?1"
    };
    tx.execute(sql, [id])?;
    Ok(())
}

/// Removes some notifications that were shown longer than `keep` ago. Returns how many; call it
/// again while there may be more.
pub fn purge(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    keep: Duration,
) -> Result<usize, qne_jobs::Error> {
    let keep = i64::try_from(keep.as_millis()).unwrap_or(i64::MAX);
    let removed = tx.execute(
        "DELETE FROM notification WHERE id IN (
             SELECT id FROM notification WHERE shown <= ?1 ORDER BY shown LIMIT ?2)",
        params![clock.now_ms().saturating_sub(keep), PURGE_STEP],
    )?;
    Ok(removed)
}

/// Asks for a request, replacing an earlier one for the same key that has not ended.
pub fn fetch(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    module: &ModuleId,
    new: &NewFetch,
) -> Result<(), Error> {
    cancel_fetch(tx, module, &new.key)?;
    let id = module.as_str();
    let sql = "SELECT count(*) FROM fetch WHERE module = ?1";
    if tx.query_row(sql, [id], |row| row.get::<_, i64>(0))? >= MAX_FETCHES {
        return Err(Error::Full);
    }
    let headers = serde_json::to_string(&new.headers).map_err(|_| Error::Invalid)?;
    tx.execute(
        "INSERT INTO fetch (module, key, url, headers, job) VALUES (?1, ?2, ?3, ?4, 0)",
        [id, &new.key, &new.url, &headers],
    )?;
    let row = tx.last_insert_rowid();
    let at = new.at.unwrap_or(0);
    let job = enqueue(tx, clock, module, FETCH, row, at, 0, FETCH_ATTEMPTS)?;
    tx.execute("UPDATE fetch SET job = ?2 WHERE id = ?1", params![row, job])?;
    Ok(())
}

pub fn cancel_fetch(tx: &Transaction<'_>, module: &ModuleId, key: &str) -> Result<(), Error> {
    let sql = "DELETE FROM fetch WHERE module = ?1 AND key = ?2 RETURNING job";
    let job = (tx.query_row(sql, [module.as_str(), key], |row| row.get(0))).optional()?;
    remove(tx, job)
}

/// None if it was cancelled, replaced, or has ended.
pub fn get_fetch(connection: &Connection, id: i64) -> Result<Option<Fetch>, qne_jobs::Error> {
    let sql = "SELECT module, key, url, headers FROM fetch WHERE id = ?1";
    let found = connection.query_row(sql, [id], |row| {
        let headers: String = row.get(3)?;
        Ok(Fetch {
            module: row.get(0)?,
            key: row.get(1)?,
            url: row.get(2)?,
            // Only `fetch` writes it.
            headers: serde_json::from_str(&headers).unwrap_or_default(),
        })
    });
    Ok(found.optional()?)
}

/// To be called with the change that stores the answer.
pub fn finish_fetch(tx: &Transaction<'_>, id: i64) -> Result<(), qne_jobs::Error> {
    tx.execute("DELETE FROM fetch WHERE id = ?1", [id])?;
    Ok(())
}

/// Whether the request for this key has failed for good. None if there is none.
pub fn fetch_failed(
    connection: &Connection,
    module: &ModuleId,
    key: &str,
) -> Result<Option<bool>, Error> {
    let sql = "SELECT job FROM fetch WHERE module = ?1 AND key = ?2";
    let job = (connection.query_row(sql, [module.as_str(), key], |row| row.get(0))).optional()?;
    let Some(job) = job else {
        return Ok(None);
    };
    match qne_jobs::get(connection, job) {
        Ok(job) => Ok(Some(job.state == JobState::Failed)),
        Err(qne_jobs::Error::NotFound) => Ok(Some(true)),
        Err(error) => Err(error.into()),
    }
}

/// The modules that asked for something that is still to happen, or have notifications.
pub fn modules(connection: &Connection) -> Result<BTreeSet<ModuleId>, Error> {
    let sql = "SELECT module FROM notification UNION SELECT module FROM fetch";
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let found = rows.collect::<Result<Vec<_>, _>>()?;
    // Only IDs were ever written here.
    Ok((found.into_iter())
        .filter_map(|id| ModuleId::try_from(id).ok())
        .collect())
}

/// Removes everything that a module asked for and all its notifications.
pub fn erase(tx: &Transaction<'_>, module: &ModuleId) -> Result<(), Error> {
    let id = module.as_str();
    tx.execute("DELETE FROM notification WHERE module = ?1", [id])?;
    tx.execute("DELETE FROM fetch WHERE module = ?1", [id])?;
    Ok(qne_jobs::remove_module(tx, id)?)
}

#[allow(clippy::too_many_arguments)]
fn enqueue(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    module: &ModuleId,
    job_type: &str,
    row: i64,
    at: i64,
    priority: i32,
    max_attempts: u32,
) -> Result<JobId, Error> {
    let job = NewJob {
        job_type: job_type.into(),
        owner_module: module.to_string(),
        workspace_id: "personal".into(),
        payload_ref: row.to_string(),
        // Row numbers are never used twice.
        idempotency_key: row.to_string(),
        priority,
        max_attempts,
        dependencies: Vec::new(),
    };
    match qne_jobs::enqueue_at(tx, clock, &job, at) {
        Err(qne_jobs::Error::TooMany) => Err(Error::Full),
        result => Ok(result?),
    }
}

/// Without a trace, or a module could fill the profile with jobs that it replaced.
fn remove(tx: &Transaction<'_>, job: Option<JobId>) -> Result<(), Error> {
    Ok(job.map_or(Ok(()), |job| qne_jobs::remove(tx, job))?)
}
