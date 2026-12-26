//! The queue. Each function is one step inside a caller's transaction, so it composes with
//! domain writes: `database.write(move |tx| enqueue(tx, &clock, &job))`.

use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::{Backoff, Clock, Error, ErrorClass, clock::millis};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JobId(i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    WaitingNetwork,
    RetryScheduled,
    Paused,
    AuthRequired,
    Failed,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct NewJob {
    pub job_type: String,
    pub owner_module: String,
    pub workspace_id: String,
    pub payload_ref: String,
    /// Enqueueing the same key again for this module, workspace and job type returns the
    /// existing job, unless that one was cancelled.
    pub idempotency_key: String,
    /// Higher runs first.
    pub priority: i32,
    pub max_attempts: u32,
    pub dependencies: Vec<JobId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRecord {
    pub id: JobId,
    pub job_type: String,
    pub owner_module: String,
    pub workspace_id: String,
    pub payload_ref: String,
    pub state: JobState,
    pub attempt: u32,
    pub next_attempt_at: i64,
    pub checkpoint: Option<String>,
    pub progress: u8,
    pub error_class: Option<String>,
    pub cancel_requested: bool,
}

/// Proof of a claim. A newer claim of the same job invalidates it.
#[derive(Debug, Clone, Copy)]
pub struct Lease {
    job: JobId,
    token: i64,
}

impl Lease {
    pub fn job(&self) -> JobId {
        self.job
    }
}

/// Adds a job, or returns the one already holding the idempotency key, as it was first
/// enqueued. While that one is still being cancelled, this fails with
/// [`Error::CancelPending`]: it will not do the work, and it has not released the key.
pub fn enqueue(tx: &Transaction<'_>, clock: &impl Clock, job: &NewJob) -> Result<JobId, Error> {
    enqueue_within(tx, clock, job)
}

/// `tx` has to be inside a transaction; a savepoint counts.
pub(crate) fn enqueue_within(
    tx: &Connection,
    clock: &impl Clock,
    job: &NewJob,
) -> Result<JobId, Error> {
    // So that a job doomed by a cancelled dependency no longer holds its key.
    cancel_dependents(tx, clock.now_ms())?;
    let existing = tx
        .query_row(
            "SELECT id, state = 'running' AND cancel_requested FROM job
             WHERE owner_module = ?1 AND workspace_id = ?2 AND job_type = ?3
                 AND idempotency_key = ?4 AND state <> 'cancelled'",
            [
                &job.owner_module,
                &job.workspace_id,
                &job.job_type,
                &job.idempotency_key,
            ],
            |row| Ok((JobId(row.get(0)?), row.get::<_, bool>(1)?)),
        )
        .optional()?;
    match existing {
        Some((id, true)) => return Err(Error::CancelPending(id)),
        Some((id, false)) => return Ok(id),
        None => {}
    }
    let now = clock.now_ms();
    tx.execute(
        "INSERT INTO job (job_type, owner_module, workspace_id, payload_ref, state, priority,
             max_attempts, next_attempt_at, idempotency_key, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'queued', ?5, ?6, ?7, ?8, ?7, ?7)",
        params![
            job.job_type,
            job.owner_module,
            job.workspace_id,
            job.payload_ref,
            job.priority,
            job.max_attempts,
            now,
            job.idempotency_key,
        ],
    )?;
    let id = tx.last_insert_rowid();
    for dependency in &job.dependencies {
        tx.execute(
            "INSERT INTO job_dependency (job_id, depends_on) VALUES (?1, ?2)",
            [id, dependency.0],
        )?;
    }
    Ok(JobId(id))
}

/// The jobs that one handler runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kind {
    pub owner_module: String,
    pub job_type: String,
}

/// `AND (owner_module, job_type) IN (...)` with parameters from number `first`.
fn only(kinds: &[Kind], first: usize) -> String {
    let rows: Vec<_> = (0..kinds.len())
        .map(|i| format!("(?{}, ?{})", first + 2 * i, first + 2 * i + 1))
        .collect();
    let rows = rows.join(", ");
    format!("AND (owner_module, job_type) IN (VALUES {rows})")
}

/// Leases the most urgent due job whose dependencies have completed. Expired leases are
/// recovered first, and jobs that depend on a cancelled job are cancelled.
pub fn claim(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    backoff: Backoff,
    lease: Duration,
) -> Result<Option<(Lease, JobRecord)>, Error> {
    claim_where(tx, clock, backoff, lease, "", &[])
}

/// [`claim`] for jobs of these kinds only, leaving out modules that already run `per_module` jobs
/// and the jobs in `except`.
pub(crate) fn claim_for(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    backoff: Backoff,
    lease: Duration,
    kinds: &[Kind],
    per_module: usize,
    except: &[JobId],
) -> Result<Option<(Lease, JobRecord)>, Error> {
    if kinds.is_empty() {
        return Ok(None);
    }
    let per_module = i64::try_from(per_module.max(1)).unwrap_or(i64::MAX);
    let mut values: Vec<&dyn rusqlite::ToSql> = vec![&per_module];
    for kind in kinds {
        values.extend::<[&dyn rusqlite::ToSql; 2]>([&kind.owner_module, &kind.job_type]);
    }
    let only = only(kinds, 3);
    let except: Vec<_> = except.iter().map(|id| id.0.to_string()).collect();
    let except = except.join(", ");
    let condition = format!(
        "{only} AND id NOT IN ({except}) AND (SELECT count(*) FROM job r
             WHERE r.state = 'running' AND r.owner_module = job.owner_module) < ?2"
    );
    claim_where(tx, clock, backoff, lease, &condition, &values)
}

/// When a job of these kinds becomes due or a lease expires, after `now`.
pub(crate) fn next_due(
    connection: &Connection,
    kinds: &[Kind],
    now: i64,
) -> Result<Option<i64>, Error> {
    if kinds.is_empty() {
        return Ok(None);
    }
    let mut values: Vec<&dyn rusqlite::ToSql> = vec![&now];
    for kind in kinds {
        values.extend::<[&dyn rusqlite::ToSql; 2]>([&kind.owner_module, &kind.job_type]);
    }
    let sql = format!(
        "SELECT min(at) FROM (
             SELECT next_attempt_at AS at FROM job
             WHERE state IN ('queued', 'retry_scheduled') {}
             UNION ALL
             SELECT lease_expires_at FROM job WHERE state = 'running')
         WHERE at > ?1",
        only(kinds, 2)
    );
    Ok(connection.query_row(&sql, values.as_slice(), |row| row.get(0))?)
}

/// `condition` starts with `AND`; its `values` start at `?2`.
fn claim_where(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    backoff: Backoff,
    lease: Duration,
    condition: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<Option<(Lease, JobRecord)>, Error> {
    recover_expired(tx, clock, backoff)?;
    let now = clock.now_ms();
    cancel_dependents(tx, now)?;
    let mut all: Vec<&dyn rusqlite::ToSql> = vec![&now];
    all.extend_from_slice(values);
    let due = tx
        .query_row(
            &format!(
                "SELECT id FROM job
             WHERE state IN ('queued', 'retry_scheduled') AND next_attempt_at <= ?1
               AND NOT EXISTS (
                   SELECT 1 FROM job_dependency d JOIN job p ON p.id = d.depends_on
                   WHERE d.job_id = job.id AND p.state <> 'completed')
               {condition}
             ORDER BY priority DESC, next_attempt_at, id
             LIMIT 1"
            ),
            all.as_slice(),
            |row| row.get(0),
        )
        .optional()?;
    let Some(id) = due else {
        return Ok(None);
    };
    let token = tx.query_row(
        "UPDATE job SET state = 'running', attempt = attempt + 1, lease_token = lease_token + 1,
             lease_expires_at = ?2, heartbeat_at = ?3, error_class = NULL, updated_at = ?3
         WHERE id = ?1
         RETURNING lease_token",
        [id, expiry(now, lease), now],
        |row| row.get(0),
    )?;
    let lease = Lease {
        job: JobId(id),
        token,
    };
    Ok(Some((lease, get(tx, lease.job)?)))
}

/// Cancels every waiting job that depends, directly or through others, on a cancelled one.
fn cancel_dependents(tx: &Connection, now: i64) -> Result<(), Error> {
    let cancel = "UPDATE job SET state = 'cancelled', error_class = 'dependency_cancelled',
             updated_at = ?1
         WHERE state NOT IN ('running', 'completed', 'cancelled') AND EXISTS (
             SELECT 1 FROM job_dependency d JOIN job p ON p.id = d.depends_on
             WHERE d.job_id = job.id AND p.state = 'cancelled')";
    // One level of the chain per pass.
    while tx.execute(cancel, [now])? > 0 {}
    Ok(())
}

/// Extends the lease and records progress. Returns `true` when cancellation was requested, so
/// the worker should stop and call [`acknowledge_cancel`].
pub fn heartbeat(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    lease: &Lease,
    extend_by: Duration,
    progress: u8,
) -> Result<bool, Error> {
    let now = clock.now_ms();
    held(
        tx,
        clock,
        lease,
        "lease_expires_at = ?4, heartbeat_at = ?3, progress = ?5",
        params![expiry(now, extend_by), progress.min(100)],
    )?;
    Ok(get(tx, lease.job)?.cancel_requested)
}

/// Stores where to resume: an opaque position, not content.
pub fn checkpoint(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    lease: &Lease,
    position: &str,
) -> Result<(), Error> {
    held(tx, clock, lease, "checkpoint = ?4", params![position])
}

pub fn complete(tx: &Transaction<'_>, clock: &impl Clock, lease: &Lease) -> Result<(), Error> {
    held(
        tx,
        clock,
        lease,
        "state = 'completed', progress = 100, lease_expires_at = NULL",
        params![],
    )
}

/// Fails with [`Error::LeaseLost`] unless the job still belongs to this lease.
pub(crate) fn check(tx: &Transaction<'_>, clock: &impl Clock, lease: &Lease) -> Result<(), Error> {
    held(tx, clock, lease, "state = state", params![])
}

/// Gives a job back that was stopped but did not fail. The attempt does not count. A job that is
/// being cancelled ends here.
pub fn release(tx: &Transaction<'_>, clock: &impl Clock, lease: &Lease) -> Result<(), Error> {
    held(
        tx,
        clock,
        lease,
        "state = CASE cancel_requested WHEN 0 THEN 'queued' ELSE 'cancelled' END,
         attempt = max(attempt - 1, 0), next_attempt_at = ?3, lease_expires_at = NULL",
        params![],
    )
}

/// Records a failed attempt. `retry_after`, such as from an HTTP `Retry-After` header, replaces
/// the backoff delay. Waiting for the network or for authorization does not use up an attempt.
pub fn fail(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    lease: &Lease,
    class: ErrorClass,
    backoff: Backoff,
    retry_after: Option<Duration>,
) -> Result<JobState, Error> {
    let (attempt, max_attempts, cancel_requested): (u32, u32, bool) = tx.query_row(
        "SELECT attempt, max_attempts, cancel_requested FROM job WHERE id = ?1",
        [lease.job.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (state, attempt) = match class {
        _ if cancel_requested => (JobState::Cancelled, attempt),
        ErrorClass::Network => (JobState::WaitingNetwork, attempt.saturating_sub(1)),
        ErrorClass::Auth => (JobState::AuthRequired, attempt.saturating_sub(1)),
        ErrorClass::Transient if attempt < max_attempts => (JobState::RetryScheduled, attempt),
        ErrorClass::Transient | ErrorClass::Permanent => (JobState::Failed, attempt),
    };
    let delay = match state {
        JobState::RetryScheduled => retry_after.unwrap_or_else(|| backoff.delay(attempt)),
        _ => Duration::ZERO,
    };
    held(
        tx,
        clock,
        lease,
        "state = ?4, attempt = ?5, next_attempt_at = ?6, error_class = ?7,
         lease_expires_at = NULL",
        params![
            state.as_str(),
            attempt,
            expiry(clock.now_ms(), delay),
            class.as_str()
        ],
    )?;
    Ok(state)
}

/// Cancels a job. A running one is only flagged: its worker learns this from [`heartbeat`].
pub fn cancel(tx: &Transaction<'_>, clock: &impl Clock, id: JobId) -> Result<(), Error> {
    let changed = tx.execute(
        "UPDATE job SET cancel_requested = 1, updated_at = ?2,
             state = CASE state WHEN 'running' THEN state ELSE 'cancelled' END
         WHERE id = ?1 AND state NOT IN ('completed', 'cancelled')",
        [id.0, clock.now_ms()],
    )?;
    transitioned(tx, id, changed)
}

pub fn acknowledge_cancel(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    lease: &Lease,
) -> Result<(), Error> {
    if !get(tx, lease.job)?.cancel_requested {
        return Err(Error::InvalidState);
    }
    held(
        tx,
        clock,
        lease,
        "state = 'cancelled', lease_expires_at = NULL",
        params![],
    )
}

pub fn pause(tx: &Transaction<'_>, clock: &impl Clock, id: JobId) -> Result<(), Error> {
    let changed = tx.execute(
        "UPDATE job SET state = 'paused', updated_at = ?2
         WHERE id = ?1 AND state IN ('queued', 'retry_scheduled', 'waiting_network')",
        [id.0, clock.now_ms()],
    )?;
    transitioned(tx, id, changed)
}

/// Queues a paused, failed or authorization-blocked job again with a fresh attempt count.
pub fn resume(tx: &Transaction<'_>, clock: &impl Clock, id: JobId) -> Result<(), Error> {
    let changed = tx.execute(
        "UPDATE job SET state = 'queued', attempt = 0, error_class = NULL,
             next_attempt_at = ?2, updated_at = ?2
         WHERE id = ?1 AND state IN ('paused', 'failed', 'auth_required')",
        [id.0, clock.now_ms()],
    )?;
    transitioned(tx, id, changed)
}

/// Queues every job that was waiting for the network. Returns how many.
pub fn network_restored(tx: &Transaction<'_>, clock: &impl Clock) -> Result<usize, Error> {
    Ok(tx.execute(
        "UPDATE job SET state = 'queued', next_attempt_at = ?1, updated_at = ?1
         WHERE state = 'waiting_network'",
        [clock.now_ms()],
    )?)
}

/// Takes back jobs whose worker stopped sending heartbeats, typically because the process died.
/// The attempt counts, so a job that keeps killing its worker ends up `failed`.
pub fn recover_expired(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    backoff: Backoff,
) -> Result<usize, Error> {
    let now = clock.now_ms();
    let expired: Vec<(i64, u32, u32, bool)> = tx
        .prepare(
            "SELECT id, attempt, max_attempts, cancel_requested FROM job
             WHERE state = 'running' AND lease_expires_at <= ?1",
        )?
        .query_map([now], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    for &(id, attempt, max_attempts, cancel_requested) in &expired {
        let state = match () {
            () if cancel_requested => JobState::Cancelled,
            () if attempt < max_attempts => JobState::RetryScheduled,
            () => JobState::Failed,
        };
        tx.execute(
            "UPDATE job SET state = ?2, next_attempt_at = ?3, error_class = 'lease_expired',
                 lease_expires_at = NULL, updated_at = ?4
             WHERE id = ?1",
            params![id, state.as_str(), expiry(now, backoff.delay(attempt)), now],
        )?;
    }
    Ok(expired.len())
}

pub fn get(connection: &Connection, id: JobId) -> Result<JobRecord, Error> {
    connection
        .query_row(
            "SELECT id, job_type, owner_module, workspace_id, payload_ref, state, attempt,
                 next_attempt_at, checkpoint, progress, error_class, cancel_requested
             FROM job WHERE id = ?1",
            [id.0],
            record,
        )
        .optional()?
        .ok_or(Error::NotFound)
}

fn record(row: &Row<'_>) -> rusqlite::Result<JobRecord> {
    Ok(JobRecord {
        id: JobId(row.get(0)?),
        job_type: row.get(1)?,
        owner_module: row.get(2)?,
        workspace_id: row.get(3)?,
        payload_ref: row.get(4)?,
        state: JobState::parse(&row.get::<_, String>(5)?).ok_or(
            rusqlite::Error::InvalidColumnType(5, "state".into(), rusqlite::types::Type::Text),
        )?,
        attempt: row.get(6)?,
        next_attempt_at: row.get(7)?,
        checkpoint: row.get(8)?,
        progress: row.get(9)?,
        error_class: row.get(10)?,
        cancel_requested: row.get(11)?,
    })
}

/// Applies `assignments` if the lease is still held and unexpired. Parameters `?1`-`?3` are the
/// job, the token and the time; `values` start at `?4`.
fn held(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    lease: &Lease,
    assignments: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<(), Error> {
    let now = clock.now_ms();
    let mut all: Vec<&dyn rusqlite::ToSql> = vec![&lease.job.0, &lease.token, &now];
    all.extend_from_slice(values);
    let changed = tx.execute(
        &format!(
            "UPDATE job SET {assignments}, updated_at = ?3
             WHERE id = ?1 AND lease_token = ?2 AND state = 'running' AND lease_expires_at > ?3"
        ),
        all.as_slice(),
    )?;
    if changed == 1 {
        Ok(())
    } else {
        Err(Error::LeaseLost)
    }
}

fn transitioned(tx: &Transaction<'_>, id: JobId, changed: usize) -> Result<(), Error> {
    if changed == 1 {
        return Ok(());
    }
    get(tx, id)?;
    Err(Error::InvalidState)
}

fn expiry(now: i64, after: Duration) -> i64 {
    now.saturating_add(millis(after.as_millis()))
}

impl JobState {
    const ALL: [Self; 9] = [
        Self::Queued,
        Self::Running,
        Self::WaitingNetwork,
        Self::RetryScheduled,
        Self::Paused,
        Self::AuthRequired,
        Self::Failed,
        Self::Completed,
        Self::Cancelled,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::WaitingNetwork => "waiting_network",
            Self::RetryScheduled => "retry_scheduled",
            Self::Paused => "paused",
            Self::AuthRequired => "auth_required",
            Self::Failed => "failed",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }
}
