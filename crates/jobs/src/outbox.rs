//! Transactional outbox. [`publish`] runs in the same transaction as the domain change;
//! [`deliver_next`] runs a consumer's effect in the same transaction as its delivery record.

use std::panic::{AssertUnwindSafe, catch_unwind};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{Backoff, Clock, Error, ErrorClass, clock::millis};

/// Attempts before a delivery becomes a dead letter.
const MAX_ATTEMPTS: u32 = 10;

/// The versioned event envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Chosen by the publisher, unique within its module and workspace. Deriving it from what
    /// happened, for example `workout:42:completed`, makes publishing idempotent.
    pub event_id: String,
    pub event_type: String,
    /// Version of the payload that `payload_ref` points to.
    pub version: u32,
    pub source_module: String,
    pub workspace_id: String,
    pub payload_ref: String,
    pub occurred_at: i64,
}

/// What identifies an event. A consumer that records what it has seen must use all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventKey {
    pub workspace_id: String,
    pub source_module: String,
    pub event_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The effect committed.
    Done,
    /// The effect rolled back and will be retried.
    Retry,
    /// The effect rolled back and the delivery is a dead letter.
    Dead,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeadLetter {
    pub consumer: String,
    pub key: EventKey,
    pub error_class: String,
}

/// Records the event for the consumers subscribed now, due at once by the host's clock.
/// Returns `false`, changing nothing, if this publisher already used the event id.
pub fn publish(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    event: &Event,
    consumers: &[&str],
) -> Result<bool, Error> {
    publish_within(tx, clock, event, consumers)
}

/// `tx` has to be inside a transaction; a savepoint counts.
pub(crate) fn publish_within(
    tx: &Connection,
    clock: &impl Clock,
    event: &Event,
    consumers: &[&str],
) -> Result<bool, Error> {
    let inserted = tx.execute(
        "INSERT INTO outbox (event_id, event_type, version, source_module, workspace_id,
             payload_ref, occurred_at, published_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (workspace_id, source_module, event_id) DO NOTHING",
        params![
            event.event_id,
            event.event_type,
            event.version,
            event.source_module,
            event.workspace_id,
            event.payload_ref,
            event.occurred_at,
            clock.now_ms(),
        ],
    )?;
    if inserted == 0 {
        return Ok(false);
    }
    for consumer in consumers {
        tx.execute(
            "INSERT INTO inbox (consumer, workspace_id, source_module, event_id, state,
                 next_attempt_at)
             VALUES (?1, ?2, ?3, ?4, 'pending', ?5)",
            params![
                consumer,
                event.workspace_id,
                event.source_module,
                event.event_id,
                clock.now_ms()
            ],
        )?;
    }
    Ok(true)
}

/// Hands the oldest due event to `handler`, or returns `None` when nothing is due.
///
/// `handler` must only write through the transaction it is given. If it fails or panics, its
/// writes are rolled back. A failed delivery does not hold back later events, so consumers must
/// not depend on order.
pub fn deliver_next(
    tx: &mut Transaction<'_>,
    clock: &impl Clock,
    backoff: Backoff,
    consumer: &str,
    handler: impl FnOnce(&Connection, &Event) -> Result<(), ErrorClass>,
) -> Result<Option<(EventKey, Delivery)>, Error> {
    let now = clock.now_ms();
    let due = tx
        .query_row(
            "SELECT o.event_id, o.event_type, o.version, o.source_module, o.workspace_id,
                 o.payload_ref, o.occurred_at, i.attempts
             FROM inbox i INDEXED BY inbox_waiting
                 CROSS JOIN outbox o USING (workspace_id, source_module, event_id)
             WHERE i.consumer = ?1 AND i.state = 'pending' AND i.next_attempt_at <= ?2
             ORDER BY i.rowid
             LIMIT 1",
            params![consumer, now],
            |row| {
                let event = Event {
                    event_id: row.get(0)?,
                    event_type: row.get(1)?,
                    version: row.get(2)?,
                    source_module: row.get(3)?,
                    workspace_id: row.get(4)?,
                    payload_ref: row.get(5)?,
                    occurred_at: row.get(6)?,
                };
                Ok((event, row.get::<_, u32>(7)?))
            },
        )
        .optional()?;
    let Some((event, attempts)) = due else {
        return Ok(None);
    };

    let savepoint = tx.savepoint()?;
    let outcome = catch_unwind(AssertUnwindSafe(|| handler(&savepoint, &event)))
        .unwrap_or(Err(ErrorClass::Transient));
    match outcome {
        Ok(()) => savepoint.commit()?,
        // Dropping a savepoint rolls it back.
        Err(_) => drop(savepoint),
    }

    let attempts = attempts + u32::from(outcome != Err(ErrorClass::Full));
    let (delivery, state, next_attempt_at) = match outcome {
        Ok(()) => (Delivery::Done, "done", now),
        Err(ErrorClass::Full) => {
            let delay = millis(backoff.cap.as_millis());
            (Delivery::Retry, "pending", now.saturating_add(delay))
        }
        Err(class) if class != ErrorClass::Permanent && attempts < MAX_ATTEMPTS => {
            let delay = millis(backoff.delay(attempts).as_millis());
            (Delivery::Retry, "pending", now.saturating_add(delay))
        }
        Err(_) => (Delivery::Dead, "dead", now),
    };
    tx.execute(
        "UPDATE inbox SET state = ?3, attempts = ?4, next_attempt_at = ?5, error_class = ?6
         WHERE consumer = ?1 AND event_id = ?2 AND workspace_id = ?7 AND source_module = ?8",
        params![
            consumer,
            event.event_id,
            state,
            attempts,
            next_attempt_at,
            outcome.err().map(ErrorClass::as_str),
            event.workspace_id,
            event.source_module,
        ],
    )?;
    let key = EventKey {
        workspace_id: event.workspace_id,
        source_module: event.source_module,
        event_id: event.event_id,
    };
    Ok(Some((key, delivery)))
}

/// When a delivery to one of `consumers` becomes due, after `now`.
pub(crate) fn next_due(
    connection: &Connection,
    consumers: &[String],
    now: i64,
) -> Result<Option<i64>, Error> {
    let mut statement = connection.prepare(
        "SELECT min(next_attempt_at) FROM inbox
         WHERE consumer = ?1 AND state = 'pending' AND next_attempt_at > ?2",
    )?;
    let mut first: Option<i64> = None;
    for consumer in consumers {
        let next: Option<i64> = statement.query_row(params![consumer, now], |row| row.get(0))?;
        first = [first, next].into_iter().flatten().min();
    }
    Ok(first)
}

pub fn dead_letters(connection: &Connection) -> Result<Vec<DeadLetter>, Error> {
    let letters = connection
        .prepare(
            "SELECT consumer, workspace_id, source_module, event_id, error_class FROM inbox
             WHERE state = 'dead' ORDER BY consumer, workspace_id, source_module, event_id",
        )?
        .query_map([], |row| {
            Ok(DeadLetter {
                consumer: row.get(0)?,
                key: EventKey {
                    workspace_id: row.get(1)?,
                    source_module: row.get(2)?,
                    event_id: row.get(3)?,
                },
                error_class: row.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(letters)
}

/// Makes a dead letter due again with a fresh attempt count.
pub fn redeliver(
    tx: &Transaction<'_>,
    clock: &impl Clock,
    consumer: &str,
    key: &EventKey,
) -> Result<(), Error> {
    let changed = tx.execute(
        "UPDATE inbox SET state = 'pending', attempts = 0, next_attempt_at = ?3,
             error_class = NULL
         WHERE consumer = ?1 AND event_id = ?2 AND state = 'dead'
             AND workspace_id = ?4 AND source_module = ?5",
        params![
            consumer,
            key.event_id,
            clock.now_ms(),
            key.workspace_id,
            key.source_module
        ],
    )?;
    if changed == 1 {
        Ok(())
    } else {
        Err(Error::NotFound)
    }
}
