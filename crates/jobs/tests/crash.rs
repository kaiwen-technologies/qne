//! Kills a real worker process and recovers. The worker is this test binary, re-executed to run
//! `worker`, which parks at a chosen point until the parent kills it.
//!
//! This shows atomicity across a process kill. It says nothing about power loss.
#![cfg(windows)]
#![allow(clippy::unwrap_used)]

mod support;

use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use qne_jobs::{
    Backoff, ErrorClass, JobState, Lease, NewJob, SCHEMA, SystemClock, claim, complete, enqueue,
    get,
    outbox::{deliver_next, publish},
    worker::{Done, Options, Registry, Workers},
};
use qne_storage::{Database, Profile};

use support::{EFFECTS, FixedClock, deliver, effects, event};

const CONSUMERS: [&str; 3] = ["habit", "goal", "timeline"];
const LEASE: Duration = Duration::from_secs(30);
const PROFILE_ENV: &str = "QNE_TEST_CRASH_PROFILE";
const KILL_AT_ENV: &str = "QNE_TEST_KILL_AT";
const READY: &str = "worker-ready";

fn open(dir: &Path) -> Profile {
    Profile::open(dir, &[SCHEMA, EFFECTS]).unwrap()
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
    let Ok(dir) = env::var(PROFILE_ENV) else {
        return;
    };
    let kill_at = env::var(KILL_AT_ENV).unwrap();
    let dir = Path::new(&dir);
    let generation = std::fs::read_to_string(dir.join("CURRENT")).unwrap();
    let wal = dir.join(generation).join("qne.db-wal");
    let profile = open(dir);
    let database = profile.database();
    let lease = claim_job(database, 0).unwrap();
    publish_workout(database);

    deliver(database, 0, "habit", Ok(()));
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
    deliver(database, 0, "timeline", Ok(()));
    if kill_at == "before-complete" {
        park();
    }
    database
        .write(move |tx| complete(tx, &FixedClock(0), &lease))
        .unwrap();
}

fn crash_and_recover(kill_at: &str, delivered_before_crash: [i64; 3]) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile");
    let profile = Profile::create(&path, "test", &[SCHEMA, EFFECTS]).unwrap();
    let job = profile
        .database()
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
    // Releases the profile lock for the worker.
    drop(profile);

    let mut child = Command::new(env::current_exe().unwrap())
        .args(["worker", "--exact", "--ignored", "--nocapture"])
        .env(PROFILE_ENV, &path)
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

    let profile = open(&path);
    let database = profile.database();
    let counts = |database: &Database| CONSUMERS.map(|consumer| effects(database, consumer));
    assert_eq!(counts(database), delivered_before_crash);
    let state = |database: &Database| database.read(|c| get(c, job)).unwrap().state;
    assert_eq!(state(database), JobState::Running);
    assert!(
        claim_job(database, 0).is_none(),
        "the lease has not expired"
    );

    // Expiry requeues with backoff; after it the job is claimed again.
    let expired = LEASE.as_millis() as i64;
    assert!(claim_job(database, expired).is_none());
    assert_eq!(state(database), JobState::RetryScheduled);
    let later = expired + Backoff::default().base.as_millis() as i64;
    let lease = claim_job(database, later).unwrap();

    publish_workout(database);
    for consumer in CONSUMERS {
        while deliver(database, later, consumer, Ok(())).is_some() {}
    }
    database
        .write(move |tx| complete(tx, &FixedClock(later), &lease))
        .unwrap();

    assert_eq!(counts(database), [1, 1, 1]);
    assert_eq!(effects(database, "filler"), 0);
    assert_eq!(state(database), JobState::Completed);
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

const JOBS: usize = 60;
/// How long a killed process keeps its jobs.
const SHORT: Duration = Duration::from_millis(300);

/// Every job writes one row and publishes one event, and the consumer writes one row for it.
fn workers(profile: Profile) -> (Arc<Profile>, Workers) {
    let profile = Arc::new(profile);
    let mut registry = Registry::default();
    registry.job("official.fitness", "import", |attempt| {
        thread::sleep(Duration::from_millis(5));
        let key = attempt.job().payload_ref.clone();
        Ok(Done::with(move |tx| {
            tx.execute("INSERT INTO effect VALUES ('job', ?1)", [&key])?;
            publish(tx, &SystemClock, &event(&key), &["timeline"])?;
            Ok(())
        }))
    });
    registry.consumer("timeline", |delivery, event| {
        let sql = "INSERT INTO effect VALUES ('timeline', ?1)";
        delivery
            .execute(sql, [&event.event_id])
            .map_err(|_| ErrorClass::Transient)?;
        Ok(())
    });
    let options = Options {
        lease: SHORT,
        backoff: Backoff {
            base: Duration::from_millis(1),
            cap: Duration::from_millis(5),
        },
        ..Options::default()
    };
    let workers = Workers::start(profile.clone(), Arc::new(SystemClock), registry, options);
    (profile, workers.unwrap())
}

/// Only does something when spawned by the test below.
#[test]
#[ignore = "helper process for the crash tests"]
fn running_workers() {
    let Ok(dir) = env::var(PROFILE_ENV) else {
        return;
    };
    let _running = workers(open(Path::new(&dir)));
    park();
}

/// Killed at whatever point it had reached, several times over.
#[test]
fn workers_that_are_killed_again_and_again_do_every_job_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile");
    let profile = Profile::create(&path, "test", &[SCHEMA, EFFECTS]).unwrap();
    let add = |tx: &mut rusqlite::Transaction<'_>| {
        for i in 0..JOBS {
            let job = NewJob {
                job_type: "import".into(),
                owner_module: "official.fitness".into(),
                workspace_id: "personal".into(),
                payload_ref: i.to_string(),
                idempotency_key: i.to_string(),
                priority: 0,
                // A kill uses one up, and this is not about giving up.
                max_attempts: 100,
                dependencies: Vec::new(),
            };
            enqueue(tx, &SystemClock, &job)?;
        }
        Ok::<_, qne_jobs::Error>(())
    };
    profile.database().write(add).unwrap();
    drop(profile);

    let done = |database: &Database| effects(database, "job");
    let mut seen = vec![0];
    let partly = |seen: &[i64]| seen.iter().any(|done| (1..JOBS as i64).contains(done));
    // On a slow computer the first ones die before they have done anything.
    for round in 0..30 {
        if round >= 6 && partly(&seen) {
            break;
        }
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["running_workers", "--exact", "--ignored", "--nocapture"])
            .env(PROFILE_ENV, &path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().ends_with(READY)));
        thread::sleep(Duration::from_millis(20 + 15 * round));
        child.kill().unwrap();
        child.wait().unwrap();
        seen.push(done(open(&path).database()));
    }
    assert!(
        seen.is_sorted(),
        "nothing that was done is undone: {seen:?}"
    );
    assert!(partly(&seen), "no kill fell into the work: {seen:?}");

    let (profile, workers) = workers(open(&path));
    let database = profile.database();
    let end = Instant::now() + Duration::from_secs(60);
    while effects(database, "timeline") < JOBS as i64 {
        assert!(Instant::now() < end, "{} jobs done", done(database));
        thread::sleep(Duration::from_millis(5));
    }
    assert!(workers.stop(Duration::from_secs(10)));
    // Neither twice nor lost, and nothing is left over.
    let counts = database.read(|connection| {
        let count = |sql| connection.query_row(sql, [], |row| row.get::<_, i64>(0));
        Ok::<_, qne_jobs::Error>([
            count("SELECT count(*) FROM effect WHERE consumer = 'job'")?,
            count("SELECT count(DISTINCT event_id) FROM effect WHERE consumer = 'job'")?,
            count("SELECT count(*) FROM effect WHERE consumer = 'timeline'")?,
            count("SELECT count(DISTINCT event_id) FROM effect WHERE consumer = 'timeline'")?,
            count("SELECT count(*) FROM job WHERE state = 'completed'")?,
        ])
    });
    assert_eq!(counts.unwrap(), [JOBS as i64; 5]);
    println!("done after each kill: {seen:?}");
}
