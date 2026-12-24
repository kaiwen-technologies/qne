//! A stand-in for module tables: each consumer's effect is one row, with no uniqueness
//! constraint, so a repeated effect would show up in the count.

use std::path::Path;

use qne_jobs::{
    Backoff, Clock, Error, ErrorClass, SCHEMA,
    outbox::{Delivery, Event, deliver_next},
};
use qne_storage::{Database, DatabaseKey, Schema};

pub const EFFECTS: Schema = Schema {
    owner: "effects",
    migrations: &["CREATE TABLE effect (consumer TEXT NOT NULL, event_id TEXT NOT NULL) STRICT;"],
};

pub struct FixedClock(pub i64);

impl Clock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.0
    }
}

pub fn create(path: &Path, key: &DatabaseKey) -> Database {
    Database::create(path, key, &[SCHEMA, EFFECTS]).unwrap()
}

pub fn event(id: &str) -> Event {
    Event {
        event_id: id.into(),
        event_type: "workout.completed".into(),
        version: 1,
        source_module: "official.fitness".into(),
        workspace_id: "personal".into(),
        payload_ref: "workout:42".into(),
        occurred_at: 0,
    }
}

/// Delivers one event to `consumer`, writing its effect and then returning `result`.
pub fn deliver(
    database: &Database,
    now: i64,
    consumer: &'static str,
    result: Result<(), ErrorClass>,
) -> Option<Delivery> {
    database
        .write(move |tx| {
            deliver_next(
                tx,
                &FixedClock(now),
                Backoff::default(),
                consumer,
                |connection, event| {
                    connection.execute(
                        "INSERT INTO effect VALUES (?1, ?2)",
                        [consumer, &event.event_id],
                    )?;
                    result
                },
            )
        })
        .unwrap()
        .map(|(_, delivery)| delivery)
}

pub fn effects(database: &Database, consumer: &'static str) -> i64 {
    database
        .read(|connection| {
            Ok::<_, Error>(connection.query_row(
                "SELECT count(*) FROM effect WHERE consumer = ?1",
                [consumer],
                |row| row.get(0),
            )?)
        })
        .unwrap()
}
