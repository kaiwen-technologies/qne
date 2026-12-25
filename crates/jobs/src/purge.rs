use std::time::Duration;

use rusqlite::{Transaction, params};

use crate::{Clock, Error, clock::millis};

/// Removes at most `limit` jobs and as many events that were finished for longer than `keep`.
/// Returns how many it removed; call it again while there may be more.
///
/// The key of a removed job and the id of a removed event are free again. So `keep` has to be
/// longer than anyone may repeat a request for the same work or publish the same event.
///
/// Jobs that failed and deliveries that are dead letters stay, because the user can still resume
/// them. So does a job that an unfinished one depends on.
pub fn purge(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    keep: Duration,
    limit: u32,
) -> Result<usize, Error> {
    let before = clock.now_ms().saturating_sub(millis(keep.as_millis()));
    let jobs: Vec<i64> = tx
        .prepare(
            "SELECT id FROM job
             WHERE state IN ('completed', 'cancelled') AND updated_at <= ?1
               AND NOT EXISTS (
                   SELECT 1 FROM job_dependency d JOIN job other ON other.id = d.job_id
                   WHERE d.depends_on = job.id AND other.state NOT IN ('completed', 'cancelled'))
             ORDER BY updated_at LIMIT ?2",
        )?
        .query_map(params![before, limit], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &jobs {
        tx.execute(
            "DELETE FROM job_dependency WHERE depends_on = ?1 OR job_id = ?1",
            [id],
        )?;
        tx.execute("DELETE FROM job WHERE id = ?1", [id])?;
    }
    // A finished delivery has the time it finished in `next_attempt_at`.
    let events: Vec<i64> = tx
        .prepare(
            "SELECT rowid FROM outbox
             WHERE published_at <= ?1
               AND NOT EXISTS (
                   SELECT 1 FROM inbox i
                   WHERE i.workspace_id = outbox.workspace_id
                     AND i.source_module = outbox.source_module AND i.event_id = outbox.event_id
                     AND (i.state <> 'done' OR i.next_attempt_at > ?1))
             ORDER BY published_at LIMIT ?2",
        )?
        .query_map(params![before, limit], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &events {
        tx.execute(
            "DELETE FROM inbox WHERE (workspace_id, source_module, event_id) =
                 (SELECT workspace_id, source_module, event_id FROM outbox WHERE rowid = ?1)",
            [id],
        )?;
        tx.execute("DELETE FROM outbox WHERE rowid = ?1", [id])?;
    }
    Ok(jobs.len() + events.len())
}
