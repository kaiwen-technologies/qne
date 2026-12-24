//! Kills a real worker process and recovers. The worker is this test binary, re-executed to run
//! `worker`, which parks at a chosen point until the parent kills it.
//!
//! This shows atomicity across a process kill. It says nothing about power loss.
#![allow(clippy::unwrap_used)]

mod support;

use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use qne_jobs::{
    Backoff, JobState, Lease, NewJob, SCHEMA, claim, complete, enqueue, get,
    outbox::{deliver_next, publish},
};
use qne_storage::{Database, DatabaseKey};

use support::{EFFECTS, FixedClock, create, deliver, effects, event};

const CONSUMERS: [&str; 3] = ["habit", "goal", "timeline"];
const LEASE: Duration = Duration::from_secs(30);
const DATABASE_ENV: &str = "QNE_TEST_CRASH_DB";
const KILL_AT_ENV: &str = "QNE_TEST_KILL_AT";
const READY: &str = "worker-ready";

/// The throwaway key is handed to the worker through an envelope file.
fn key_for(path: &Path) -> DatabaseKey {
    let dir = path.parent().unwrap();
    qne_storage::RecoveryEnvelope::from_bytes(&std::fs::read(dir.join("envelope")).unwrap())
        .unwrap()
        .open("test")
        .unwrap()
}

fn claim_job(database: &Database, now: i64) -> Option<Lease> {
    database
        .write(move |tx| {
            let claimed = claim(tx, &FixedClock(now), Backoff::default(), LEASE)?;
            Ok::<_, qne_jobs::Error>(claimed.map(|(lease, _)| lease))
        })
        .unwrap()
}

/// What the job does: record the finished workout once, then update every subscriber.
fn publish_workout(database: &Database) {
    database
        .write(|tx| {
            publish(
                tx,
                &FixedClock(0),
                &event("workout:42:completed"),
                &CONSUMERS,
            )
        })
        .unwrap();
}

fn park() -> ! {
    println!("{READY}");
    std::io::stdout().flush().unwrap();
    loop {
        thread::park();
    }
}

/// Only does something when spawned by a test below.
#[test]
#[ignore = "helper process for the crash tests"]
fn worker() {
    let Ok(path) = env::var(DATABASE_ENV) else {
        return;
    };
    let kill_at = env::var(KILL_AT_ENV).unwrap();
    let path = Path::new(&path);
    let database = Database::open(path, &key_for(path), &[SCHEMA, EFFECTS]).unwrap();
    let lease = claim_job(&database, 0).unwrap();
    publish_workout(&database);

    deliver(&database, 0, "habit", Ok(()));
    let wal = path.with_file_name("a.db-wal");
    let mid_effect = kill_at == "mid-effect";
    database
        .write(move |tx| {
            deliver_next(
                tx,
                &FixedClock(0),
                Backoff::default(),
                "goal",
                |connection, event| {
                    connection
                        .execute("INSERT INTO effect VALUES ('goal', ?1)", [&event.event_id])?;
                    if mid_effect {
                        // With a tiny cache, uncommitted pages spill into the WAL.
                        let size = || std::fs::metadata(&wal).map_or(0, |wal| wal.len());
                        let before = size();
                        connection.execute_batch(
                            "PRAGMA cache_size = 1;
                             WITH RECURSIVE n (i) AS (
                                 SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
                             INSERT INTO effect SELECT 'filler', hex(zeroblob(100)) FROM n;",
                        )?;
                        // Parking is what lets the parent proceed, so it proves the growth.
                        if size() > before {
                            park();
                        }
                    }
                    Ok(())
                },
            )
        })
        .unwrap();
    deliver(&database, 0, "timeline", Ok(()));
    if kill_at == "before-complete" {
        park();
    }
    database
        .write(move |tx| complete(tx, &FixedClock(0), &lease))
        .unwrap();
}

fn crash_and_recover(kill_at: &str, delivered_before_crash: [i64; 3]) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let key = DatabaseKey::generate().unwrap();
    let envelope = qne_storage::RecoveryEnvelope::seal(&key, "test").unwrap();
    std::fs::write(dir.path().join("envelope"), envelope.to_bytes().unwrap()).unwrap();

    let database = create(&path, &key);
    let job = database
        .write(|tx| {
            enqueue(
                tx,
                &FixedClock(0),
                &NewJob {
                    job_type: "workout.completed".into(),
                    owner_module: "official.fitness".into(),
                    workspace_id: "personal".into(),
                    payload_ref: "workout:42".into(),
                    idempotency_key: "workout:42".into(),
                    priority: 0,
                    max_attempts: 3,
                    dependencies: Vec::new(),
                },
            )
        })
        .unwrap();
    drop(database);

    let mut child = Command::new(env::current_exe().unwrap())
        .args(["worker", "--exact", "--ignored", "--nocapture"])
        .env(DATABASE_ENV, &path)
        .env(KILL_AT_ENV, kill_at)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // The harness prints on the same line, so match the suffix. EOF means the worker died.
    let reached = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .any(|line| line.unwrap().ends_with(READY));
    assert!(reached, "the worker exited before the kill point");
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());

    let database = Database::open(&path, &key, &[SCHEMA, EFFECTS]).unwrap();
    let counts = |database: &Database| CONSUMERS.map(|consumer| effects(database, consumer));
    assert_eq!(counts(&database), delivered_before_crash);
    let state = |database: &Database| database.read(|c| get(c, job)).unwrap().state;
    assert_eq!(state(&database), JobState::Running);
    assert!(
        claim_job(&database, 0).is_none(),
        "the lease has not expired"
    );

    // Expiry requeues with backoff; after it the job is claimed again.
    let expired = LEASE.as_millis() as i64;
    assert!(claim_job(&database, expired).is_none());
    assert_eq!(state(&database), JobState::RetryScheduled);
    let later = expired + Backoff::default().base.as_millis() as i64;
    let lease = claim_job(&database, later).unwrap();

    publish_workout(&database);
    for consumer in CONSUMERS {
        while deliver(&database, later, consumer, Ok(())).is_some() {}
    }
    database
        .write(move |tx| complete(tx, &FixedClock(later), &lease))
        .unwrap();

    assert_eq!(counts(&database), [1, 1, 1]);
    assert_eq!(effects(&database, "filler"), 0);
    assert_eq!(state(&database), JobState::Completed);
    database
        .read(|connection| {
            let check: String =
                connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
            assert_eq!(check, "ok");
            Ok::<_, qne_jobs::Error>(())
        })
        .unwrap();
}

#[test]
fn killed_inside_an_effect_leaves_no_partial_write_and_completes_once() {
    crash_and_recover("mid-effect", [1, 0, 0]);
}

#[test]
fn killed_after_the_effects_but_before_completion_does_not_repeat_them() {
    crash_and_recover("before-complete", [1, 1, 1]);
}
