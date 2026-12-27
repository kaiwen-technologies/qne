#![allow(clippy::unwrap_used)]

mod support;

use std::time::Duration;

use qne_jobs::{
    Backoff, Clock, Error, ErrorClass, JobId, NewJob, SCHEMA, SystemClock, cancel, claim, complete,
    enqueue, fail,
    outbox::{dead_letters, publish},
    purge,
};
use qne_storage::{Database, DatabaseKey, Schema};
use rusqlite::Transaction;

use support::{EFFECTS, FixedClock, deliver, effects, event};

const DAY: i64 = 86_400_000;
const KEEP: Duration = Duration::from_secs(30 * 86_400);

fn database() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let key = DatabaseKey::generate().unwrap();
    let database = Database::create(&dir.path().join("a.db"), &key, &[SCHEMA, EFFECTS]).unwrap();
    (dir, database)
}

fn add(tx: &Transaction<'_>, now: i64, key: &str, dependencies: Vec<JobId>) -> JobId {
    let job = NewJob {
        job_type: "upload".into(),
        owner_module: "official.gallery".into(),
        workspace_id: "personal".into(),
        payload_ref: "asset:1".into(),
        idempotency_key: key.into(),
        priority: 0,
        max_attempts: 1,
        dependencies,
    };
    enqueue(tx, &FixedClock(now), &job).unwrap()
}

/// Runs the next job and ends it.
fn run(tx: &Transaction<'_>, now: i64, end: Result<(), ErrorClass>) -> JobId {
    let (clock, backoff) = (FixedClock(now), Backoff::default());
    let claimed = claim(tx, &clock, backoff, Duration::from_secs(60)).unwrap();
    let (lease, job) = claimed.unwrap();
    match end {
        Ok(()) => complete(tx, &clock, &lease).unwrap(),
        Err(class) => drop(fail(tx, &clock, &lease, class, backoff, None).unwrap()),
    }
    job.id
}

fn keys(tx: &Transaction<'_>) -> Vec<String> {
    let mut rows = tx
        .prepare("SELECT idempotency_key FROM job ORDER BY id")
        .unwrap();
    let rows = rows.query_map([], |row| row.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

#[test]
fn only_finished_jobs_leave_and_only_after_the_time() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            add(tx, 0, "done", vec![]);
            run(tx, DAY, Ok(()));
            add(tx, 0, "failed", vec![]);
            run(tx, DAY, Err(ErrorClass::Permanent));
            add(tx, 0, "network", vec![]);
            run(tx, DAY, Err(ErrorClass::Network));
            let cancelled = add(tx, 0, "cancelled", vec![]);
            cancel(tx, &FixedClock(DAY), cancelled)?;
            add(tx, 0, "queued", vec![]);
            assert_eq!(purge(tx, &FixedClock(31 * DAY - 1), KEEP, 100)?, 0);
            assert_eq!(purge(tx, &FixedClock(31 * DAY), KEEP, 100)?, 2);
            assert_eq!(keys(tx), ["failed", "network", "queued"]);
            // The key is free: this is a new job.
            add(tx, 31 * DAY, "done", vec![]);
            assert_eq!(keys(tx).len(), 4);
            Ok::<_, Error>(())
        })
        .unwrap();
}

#[test]
fn a_job_stays_while_an_unfinished_one_depends_on_it() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            let first = add(tx, 0, "first", vec![]);
            assert_eq!(run(tx, 0, Ok(())), first);
            let second = add(tx, 0, "second", vec![first]);
            assert_eq!(purge(tx, &FixedClock(60 * DAY), KEEP, 100)?, 0);
            assert_eq!(run(tx, 60 * DAY, Ok(())), second);
            // The second has only just finished.
            assert_eq!(purge(tx, &FixedClock(61 * DAY), KEEP, 100)?, 1);
            assert_eq!(keys(tx), ["second"]);
            assert_eq!(purge(tx, &FixedClock(90 * DAY), KEEP, 100)?, 1);
            let edges: i64 =
                tx.query_row("SELECT count(*) FROM job_dependency", [], |row| row.get(0))?;
            assert_eq!(edges, 0);
            Ok::<_, Error>(())
        })
        .unwrap();
}

#[test]
fn an_event_stays_until_every_consumer_has_had_it() {
    let (_dir, database) = database();
    let publish_to = |id: &'static str, consumers: &'static [&'static str]| {
        database
            .write(move |tx| {
                // What the publisher says about the time does not count.
                let mut event = event(id);
                event.occurred_at = i64::MAX;
                publish(tx, &FixedClock(0), &event, consumers)
            })
            .unwrap()
    };
    let purge_at = |now: i64| {
        (database)
            .write(move |tx| purge(tx, &FixedClock(now), KEEP, 100))
            .unwrap()
    };
    assert!(publish_to("nobody", &[]));
    assert!(publish_to("both", &["habit", "goal"]));
    deliver(&database, 0, "habit", Ok(()));
    assert_eq!(purge_at(30 * DAY - 1), 0);
    assert_eq!(purge_at(40 * DAY), 1);
    deliver(&database, 40 * DAY, "goal", Ok(()));
    assert!(!publish_to("both", &["habit", "goal"]), "it is still known");
    assert_eq!(purge_at(69 * DAY), 0);
    assert_eq!(purge_at(70 * DAY), 1);

    assert!(publish_to("dead", &["habit", "goal"]));
    deliver(&database, 0, "habit", Ok(()));
    deliver(&database, 0, "goal", Err(ErrorClass::Permanent));
    assert_eq!(purge_at(1000 * DAY), 0);
    assert_eq!(database.read(dead_letters).unwrap().len(), 1);
    assert_eq!(effects(&database, "habit"), 2);
}

#[test]
fn it_works_in_steps() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            for i in 0..5 {
                add(tx, 0, &i.to_string(), vec![]);
                run(tx, i, Ok(()));
            }
            let clock = FixedClock(31 * DAY);
            assert_eq!(purge(tx, &clock, KEEP, 2)?, 2);
            assert_eq!(keys(tx), ["2", "3", "4"], "the oldest go first");
            assert_eq!(purge(tx, &clock, KEEP, 2)?, 2);
            assert_eq!(purge(tx, &clock, KEEP, 2)?, 1);
            assert_eq!(purge(tx, &clock, KEEP, 2)?, 0);
            Ok::<_, Error>(())
        })
        .unwrap();
}

/// Not a benchmark: it fails only if removing a row reads a whole table.
#[test]
fn a_large_backlog_is_removed_through_indexes() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            for sql in [
                "SELECT id FROM job WHERE state IN ('completed', 'cancelled') AND updated_at <= 1
                 ORDER BY updated_at",
                "SELECT rowid FROM outbox WHERE published_at <= 1 ORDER BY published_at",
                "SELECT 1 FROM job_dependency WHERE depends_on = 1",
                "SELECT 1 FROM inbox WHERE workspace_id = 'a' AND source_module = 'b'
                 AND event_id = 'c'",
            ] {
                let mut plan = tx.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
                let plan = plan.query_map([], |row| row.get::<_, String>(3))?;
                let plan: Vec<String> = plan.collect::<Result<_, _>>()?;
                assert_eq!(plan.len(), 1, "{plan:?}");
                assert!(plan[0].starts_with("SEARCH"), "{plan:?}");
            }
            Ok::<_, Error>(())
        })
        .unwrap();
}

/// Events from before the change have no time of their own and count from the upgrade.
#[test]
fn a_database_of_the_first_version_is_upgraded_with_its_content() {
    const FIRST: Schema = Schema {
        owner: "jobs",
        migrations: &[include_str!("../src/schema_v1.sql")],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let key = DatabaseKey::generate().unwrap();
    let old = Database::create(&path, &key, &[FIRST]).unwrap();
    old.write(|tx| {
        // By hand, because the code of today needs the schema of today.
        tx.execute_batch(
            "INSERT INTO job (job_type, owner_module, workspace_id, payload_ref, state, priority,
                 max_attempts, next_attempt_at, idempotency_key, created_at, updated_at)
             VALUES ('t', 'm', 'w', 'r', 'completed', 0, 1, 0, 'done', 0, 0),
                 ('t', 'm', 'w', 'r', 'queued', 0, 1, 0, 'queued', 0, 0);
             INSERT INTO outbox VALUES ('e1', 't', 1, 'm', 'w', 'r', 5), ('e2', 't', 1, 'm', 'w', 'r', 5);
             INSERT INTO inbox VALUES ('habit', 'w', 'm', 'e1', 'done', 1, 5, NULL),
                 ('habit', 'w', 'm', 'e2', 'pending', 0, 5, NULL);",
        )?;
        Ok::<_, Error>(())
    })
    .unwrap();
    drop(old);
    let new = Database::open(&path, &key, &[SCHEMA]).unwrap();
    new.write(|tx| {
        assert_eq!(keys(tx), ["done", "queued"]);
        // The clock of this computer is far beyond the first of these times.
        assert_eq!(purge(tx, &FixedClock(31 * DAY), KEEP, 100)?, 1);
        assert_eq!(keys(tx), ["queued"]);
        let now = SystemClock.now_ms();
        assert_eq!(purge(tx, &FixedClock(now + 29 * DAY), KEEP, 100)?, 0);
        assert_eq!(purge(tx, &FixedClock(now + 31 * DAY), KEEP, 100)?, 1);
        let left: String = tx.query_row("SELECT event_id FROM outbox", [], |row| row.get(0))?;
        assert_eq!(left, "e2");
        Ok::<_, Error>(())
    })
    .unwrap();
}

/// This is the price of removing anything, and why the time is a decision of the owner: for as long
/// as finished work is kept, a repeated request or event does nothing, and after that it runs again.
#[test]
fn what_was_removed_can_run_again() {
    let (_dir, database) = database();
    let repeat = |now: i64| {
        let job = database
            .write(move |tx| {
                publish(tx, &FixedClock(now), &event("walk"), &["habit"])?;
                Ok::<_, Error>(add(tx, now, "walk", vec![]))
            })
            .unwrap();
        deliver(&database, now, "habit", Ok(()));
        job
    };
    let purge_at = |now: i64| {
        (database)
            .write(move |tx| purge(tx, &FixedClock(now), KEEP, 100))
            .unwrap()
    };
    let first = repeat(0);
    let ran = database.write(|tx| Ok::<_, Error>(run(tx, 0, Ok(()))));
    assert_eq!(ran.unwrap(), first);

    purge_at(30 * DAY - 1);
    assert_eq!(repeat(30 * DAY - 1), first);
    assert_eq!(effects(&database, "habit"), 1);

    assert_eq!(purge_at(30 * DAY), 2);
    let second = repeat(30 * DAY);
    assert_ne!(second, first);
    let ran = database.write(|tx| Ok::<_, Error>(run(tx, 30 * DAY, Ok(()))));
    assert_eq!(ran.unwrap(), second);
    assert_eq!(effects(&database, "habit"), 2);
}
