//! How the time per job grows with the number of jobs, on this computer:
//! `cargo run --release -p qne-jobs --example backlog`
#![allow(clippy::unwrap_used)]

use std::{
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use qne_jobs::{
    Error, NewJob, SCHEMA, SystemClock, enqueue,
    outbox::{Event, publish},
    worker::{Done, Options, Registry, Workers},
};
use qne_storage::{Database, DatabaseKey};
use rusqlite::Transaction;

const RUN: usize = 500;

fn add(tx: &Transaction<'_>, i: usize) -> Result<(), Error> {
    let job = NewJob {
        job_type: "upload".into(),
        owner_module: "official.gallery".into(),
        workspace_id: "personal".into(),
        payload_ref: "asset:1".into(),
        idempotency_key: i.to_string(),
        priority: 0,
        max_attempts: 3,
        dependencies: Vec::new(),
    };
    enqueue(tx, &SystemClock, &job).map(|_| ())
}

fn event(i: i32) -> Event {
    Event {
        event_id: i.to_string(),
        event_type: "asset.added".into(),
        version: 1,
        source_module: "official.gallery".into(),
        workspace_id: "personal".into(),
        payload_ref: "asset:1".into(),
        occurred_at: 0,
    }
}

fn main() {
    println!("waiting  finished  enqueue one  run one  deliver one");
    for (waiting, finished) in [(1000, 0), (9000, 0), (1000, 30_000), (1000, 100_000)] {
        let dir = tempfile::tempdir().unwrap();
        let key = DatabaseKey::generate().unwrap();
        let database = Database::create(&dir.path().join("a.db"), &key, &[SCHEMA]).unwrap();
        let database = Arc::new(database);
        // Copied, because this is not what is measured.
        let fill = move |tx: &mut Transaction<'_>| {
            add(tx, 0)?;
            tx.execute(
                "INSERT INTO job (job_type, owner_module, workspace_id, payload_ref, state, priority,
                     max_attempts, next_attempt_at, idempotency_key, created_at, updated_at)
                 WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                 SELECT job_type, owner_module, workspace_id, payload_ref,
                     iif(i < ?2, 'completed', 'queued'), 0, 3, 0, 'n' || i, 0, 0 FROM n, job
                 WHERE job.id = 1",
                [waiting + finished, finished],
            )?;
            // The same for events.
            (0..waiting + finished).try_for_each(|i| {
                publish(tx, &SystemClock, &event(i), &["timeline"]).map(|_| ())
            })?;
            tx.execute(
                "UPDATE inbox SET state = 'done' WHERE rowid <= ?1",
                [finished],
            )?;
            Ok::<_, Error>(())
        };
        database.write(fill).unwrap();

        let start = Instant::now();
        let many = |tx: &mut Transaction<'_>| (1..=RUN).try_for_each(|i| add(tx, i));
        database.write(many).unwrap();
        let enqueue = start.elapsed() / RUN as u32;

        let (ended, ends) = channel();
        let mut registry = Registry::default();
        registry.job("official.gallery", "upload", move |_| {
            let _ = ended.send(());
            Ok(Done::default())
        });
        let start = Instant::now();
        let clock = Arc::new(SystemClock);
        let workers = Workers::start(
            database.clone(),
            clock.clone(),
            registry,
            Options::default(),
        )
        .unwrap();
        for _ in 0..RUN {
            ends.recv_timeout(Duration::from_secs(120)).unwrap();
        }
        let run = start.elapsed() / RUN as u32;
        assert!(workers.stop(Duration::from_secs(10)));

        let (heard, hears) = channel();
        let mut registry = Registry::default();
        registry.consumer("timeline", move |_, _| {
            let _ = heard.send(());
            Ok(())
        });
        let start = Instant::now();
        let workers = Workers::start(database, clock, registry, Options::default()).unwrap();
        for _ in 0..RUN {
            hears.recv_timeout(Duration::from_secs(120)).unwrap();
        }
        let deliver = start.elapsed() / RUN as u32;
        assert!(workers.stop(Duration::from_secs(10)));
        println!("{waiting:7}  {finished:8}  {enqueue:>11.0?}  {run:>7.0?}  {deliver:>11.0?}");
    }
}
