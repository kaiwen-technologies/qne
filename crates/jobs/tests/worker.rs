//! Real threads on a real encrypted database. Time is a number that the tests move, except for
//! retries, which use very short delays.
#![allow(clippy::unwrap_used)]

mod support;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use qne_jobs::{
    Backoff, Clock, Error, ErrorClass, JobId, JobRecord, JobState, NewJob, SCHEMA, SystemClock,
    cancel, enqueue, get,
    outbox::{dead_letters, publish},
    worker::{Attempt, Done, Failure, Options, Registry, Workers},
};
use qne_storage::{Database, DatabaseKey};

use support::{EFFECTS, effects, event};

const MODULE: &str = "official.gallery";
const LONG: Duration = Duration::from_secs(20);

struct Setup {
    database: Arc<Database>,
    clock: Arc<dyn Clock + Send + Sync>,
    _dir: tempfile::TempDir,
}

#[derive(Default)]
struct ManualClock(AtomicI64);

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

fn setup(clock: Arc<dyn Clock + Send + Sync>) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let key = DatabaseKey::generate().unwrap();
    let database = Database::create(&dir.path().join("a.db"), &key, &[SCHEMA, EFFECTS]).unwrap();
    Setup {
        database: Arc::new(database),
        clock,
        _dir: dir,
    }
}

fn real() -> Setup {
    setup(Arc::new(SystemClock))
}

/// Errors that a test does not expect end it.
fn options() -> Options {
    Options {
        backoff: Backoff {
            base: Duration::from_millis(2),
            cap: Duration::from_millis(20),
        },
        on_error: |error| panic!("{error}"),
        ..Options::default()
    }
}

impl Setup {
    fn start(&self, registry: Registry, options: Options) -> Workers {
        let database: Arc<Database> = Arc::clone(&self.database);
        Workers::start(database, Arc::clone(&self.clock), registry, options).unwrap()
    }

    fn add(&self, module: &str, job_type: &str, key: &str) -> JobId {
        let job = NewJob {
            job_type: job_type.into(),
            owner_module: module.into(),
            workspace_id: "personal".into(),
            payload_ref: "asset:1".into(),
            idempotency_key: key.into(),
            priority: 0,
            max_attempts: 3,
            dependencies: Vec::new(),
        };
        let clock = Arc::clone(&self.clock);
        (self.database)
            .write(move |tx| enqueue(tx, &clock, &job))
            .unwrap()
    }

    fn job(&self, id: JobId) -> JobRecord {
        self.database
            .read(|connection| get(connection, id))
            .unwrap()
    }

    fn reaches(&self, id: JobId, state: JobState) -> JobRecord {
        until(|| Some(self.job(id)).filter(|job| job.state == state))
    }

    fn cancel(&self, id: JobId) {
        let clock = Arc::clone(&self.clock);
        self.database
            .write(move |tx| cancel(tx, &clock, id))
            .unwrap();
    }
}

/// How long this takes decides nothing; it only ends a test that has failed.
fn until<T>(mut test: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(value) = test() {
            return value;
        }
        assert!(Instant::now() < end, "it never happened");
        thread::sleep(Duration::from_millis(2));
    }
}

fn effect(name: &'static str) -> Done {
    Done::with(move |tx| {
        tx.execute("INSERT INTO effect VALUES (?1, 'x')", [name])?;
        Ok(())
    })
}

type HandlerFn = dyn Fn(&Attempt) -> Result<Done, Failure> + Send + Sync;

/// A handler that says when it starts and ends with the next result it is sent, unless it is told
/// to stop.
fn held() -> (
    Box<HandlerFn>,
    Receiver<JobRecord>,
    Sender<Result<Done, Failure>>,
) {
    let (started, starts) = channel();
    let (finish, results) = channel();
    let results = Mutex::new(results);
    let handler = move |attempt: &Attempt| {
        started.send(attempt.job().clone()).unwrap();
        loop {
            if let Ok(result) = results.lock().unwrap().try_recv() {
                return result;
            }
            if attempt.wait(Duration::from_millis(1)) {
                return Err(Failure::Stopped);
            }
        }
    };
    (Box::new(handler), starts, finish)
}

#[test]
fn a_job_runs_and_its_effect_commits_with_it() {
    let setup = real();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", |attempt| {
        attempt.progress(50);
        attempt.checkpoint("half")?;
        assert_eq!(attempt.job().payload_ref, "asset:1");
        Ok(effect("done"))
    });
    let first = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    let job = setup.reaches(first, JobState::Completed);
    assert_eq!((job.attempt, job.progress), (1, 100));
    assert_eq!(job.checkpoint.as_deref(), Some("half"));
    // One that comes while everybody sleeps.
    let second = setup.add(MODULE, "upload", "b");
    workers.wake();
    setup.reaches(second, JobState::Completed);
    assert_eq!(effects(&setup.database, "done"), 2);
    assert!(workers.stop(LONG));
}

#[test]
fn jobs_without_a_handler_wait_and_names_belong_to_modules() {
    let setup = real();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", |_| Ok(Done::default()));
    let other = setup.add("official.other", "upload", "a");
    let unknown = setup.add(MODULE, "unknown", "a");
    let mine = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    setup.reaches(mine, JobState::Completed);
    assert!(workers.stop(LONG));
    for id in [other, unknown] {
        assert_eq!(setup.job(id).state, JobState::Queued);
        assert_eq!(setup.job(id).attempt, 0);
    }
}

#[test]
fn neither_all_jobs_nor_one_module_exceed_their_limits() {
    let setup = real();
    let (one, one_starts, one_finish) = held();
    let (two, two_starts, two_finish) = held();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", one);
    registry.job("official.other", "upload", two);
    for key in ["a", "b", "c", "d"] {
        setup.add(MODULE, "upload", key);
    }
    for key in ["a", "b", "c", "d"] {
        setup.add("official.other", "upload", key);
    }
    let options = Options {
        threads: 3,
        per_module: 2,
        ..options()
    };
    let workers = setup.start(registry, options);
    let running = || {
        setup.database.read(|connection| {
            let count = "SELECT count(*), count(*) FILTER (WHERE owner_module = 'official.gallery')
                 FROM job WHERE state = 'running'";
            let read = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
            Ok::<(i64, i64), Error>(connection.query_row(count, [], read)?)
        })
    };
    until(|| (running().unwrap().0 == 3).then_some(()));
    let (mut started, mut most, mut most_of_one) = (0, 0, 0);
    while started < 8 {
        for starts in [&one_starts, &two_starts] {
            started += starts.try_iter().count();
        }
        let (all, of_one) = running().unwrap();
        (most, most_of_one) = (most.max(all), most_of_one.max(of_one));
        assert!(all - of_one <= 2);
        // One each: whatever module it is, one of the running jobs can end.
        for finish in [&one_finish, &two_finish] {
            finish.send(Ok(Done::default())).unwrap();
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(most, 3);
    assert_eq!(most_of_one, 2);
    assert!(workers.stop(LONG));
}

#[test]
fn a_failing_or_panicking_job_is_tried_again_and_then_fails() {
    let setup = real();
    let runs = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&runs);
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", move |_| {
        match counter.fetch_add(1, Ordering::SeqCst) {
            0 => panic!("a fault in the handler"),
            1 => Err(ErrorClass::Transient.into()),
            _ => Err(Failure::RetryAfter(Duration::from_millis(1))),
        }
    });
    let id = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    let job = setup.reaches(id, JobState::Failed);
    assert_eq!(job.attempt, 3);
    assert_eq!(runs.load(Ordering::SeqCst), 3);
    assert!(workers.stop(LONG));
}

#[test]
fn an_effect_that_fails_leaves_nothing_and_is_tried_again() {
    let setup = real();
    let runs = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&runs);
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", move |_| {
        let run = counter.fetch_add(1, Ordering::SeqCst);
        Ok(Done::with(move |tx| {
            tx.execute("INSERT INTO effect VALUES ('done', 'x')", [])?;
            match run {
                0 => Err(Error::NotFound),
                1 => panic!("a fault in the effect"),
                _ => Ok(()),
            }
        }))
    });
    let id = setup.add(MODULE, "upload", "a");
    let options = Options {
        on_error: |_| {},
        ..options()
    };
    let workers = setup.start(registry, options);
    assert_eq!(setup.reaches(id, JobState::Completed).attempt, 3);
    assert_eq!(effects(&setup.database, "done"), 1);
    assert!(workers.stop(LONG));
}

#[test]
fn cancelling_reaches_a_running_job() {
    let setup = real();
    let (handler, starts, _finish) = held();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", handler);
    let id = setup.add(MODULE, "upload", "a");
    // The lease would be renewed only after longer than the test waits.
    let options = Options {
        lease: 6 * LONG,
        ..options()
    };
    let workers = setup.start(registry, options);
    starts.recv_timeout(LONG).unwrap();
    setup.cancel(id);
    workers.wake();
    setup.reaches(id, JobState::Cancelled);
    assert!(workers.stop(LONG));
    assert!(starts.try_recv().is_err(), "it was started again");
}

#[test]
fn closing_gives_jobs_back_without_using_an_attempt() {
    let setup = real();
    let (handler, starts, _finish) = held();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", move |attempt| {
        attempt.checkpoint("here")?;
        handler(attempt)
    });
    let id = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    starts.recv_timeout(LONG).unwrap();
    assert!(workers.stop(LONG));
    let job = setup.job(id);
    assert_eq!((job.state, job.attempt), (JobState::Queued, 0));

    let mut registry = Registry::default();
    registry.job(MODULE, "upload", |attempt| {
        assert_eq!(attempt.job().checkpoint.as_deref(), Some("here"));
        Ok(Done::default())
    });
    let workers = setup.start(registry, options());
    assert_eq!(setup.reaches(id, JobState::Completed).attempt, 1);
    assert!(workers.stop(LONG));
}

#[test]
fn closing_does_not_wait_for_ever() {
    let setup = real();
    let (started, starts) = channel();
    let (end, ends) = channel::<()>();
    let ends = Mutex::new(ends);
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", move |_| {
        started.send(()).unwrap();
        let _ = ends.lock().unwrap().recv();
        Ok(effect("late"))
    });
    let id = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    starts.recv_timeout(LONG).unwrap();
    assert!(!workers.stop(Duration::from_millis(50)));
    assert_eq!(setup.job(id).state, JobState::Running);
    // It still holds the job, so what it finishes counts.
    end.send(()).unwrap();
    setup.reaches(id, JobState::Completed);
    assert_eq!(effects(&setup.database, "late"), 1);
}

#[test]
fn a_job_that_stops_without_being_asked_uses_up_its_attempts() {
    let setup = real();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", |_| Err(Failure::Stopped));
    let id = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    assert_eq!(setup.reaches(id, JobState::Failed).attempt, 3);
    assert!(workers.stop(LONG));
}

#[test]
fn a_long_job_keeps_its_lease() {
    let clock = Arc::new(ManualClock::default());
    let setup = setup(Arc::clone(&clock) as _);
    let (handler, starts, finish) = held();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", handler);
    let id = setup.add(MODULE, "upload", "a");
    // Renewed every 20 ms of real time; the lease itself is counted by the clock of the test.
    let options = Options {
        lease: Duration::from_millis(60),
        ..options()
    };
    let workers = setup.start(registry, options);
    starts.recv_timeout(LONG).unwrap();
    for _ in 0..5 {
        let now = clock.0.fetch_add(40, Ordering::SeqCst) + 40;
        until(|| {
            let renewed = setup.database.read(|connection| {
                let sql = "SELECT heartbeat_at FROM job";
                Ok::<i64, Error>(connection.query_row(sql, [], |row| row.get(0))?)
            });
            (renewed.unwrap() == now).then_some(())
        });
    }
    finish.send(Ok(effect("done"))).unwrap();
    assert_eq!(setup.reaches(id, JobState::Completed).attempt, 1);
    assert!(starts.try_recv().is_err(), "it ran twice");
    assert!(workers.stop(LONG));
}

/// As after the computer slept: the job belongs to nobody, and the old attempt must not write.
#[test]
fn an_attempt_that_lost_its_lease_changes_nothing() {
    let clock = Arc::new(ManualClock::default());
    let setup = setup(Arc::clone(&clock) as _);
    let (told, tells) = channel();
    let (handler, starts, finish) = held();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", move |attempt| {
        if attempt.job().attempt > 1 {
            return handler(attempt);
        }
        told.send(None).unwrap();
        while !attempt.wait(Duration::from_millis(1)) {}
        let refused = attempt.write(|tx| {
            tx.execute("INSERT INTO effect VALUES ('done', 'x')", [])?;
            Ok(())
        });
        told.send(Some(matches!(refused, Err(Error::LeaseLost))))
            .unwrap();
        Ok(effect("done"))
    });
    let id = setup.add(MODULE, "upload", "a");
    let options = Options {
        lease: Duration::from_millis(60),
        on_error: |error| assert!(matches!(error, Error::LeaseLost), "{error}"),
        ..options()
    };
    let workers = setup.start(registry, options);
    assert_eq!(tells.recv_timeout(LONG).unwrap(), None);
    clock.0.fetch_add(1000, Ordering::SeqCst);
    assert_eq!(tells.recv_timeout(LONG).unwrap(), Some(true));
    setup.reaches(id, JobState::RetryScheduled);
    clock.0.fetch_add(20, Ordering::SeqCst);
    workers.wake();
    starts.recv_timeout(LONG).unwrap();
    assert_eq!(effects(&setup.database, "done"), 0);
    finish.send(Ok(effect("done"))).unwrap();
    setup.reaches(id, JobState::Completed);
    assert_eq!(effects(&setup.database, "done"), 1);
    assert!(workers.stop(LONG));
}

#[test]
fn jobs_start_when_the_one_they_depend_on_has_ended() {
    let setup = real();
    let (handler, starts, finish) = held();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", handler);
    let first = setup.add(MODULE, "upload", "a");
    let after = |key: &str| {
        let job = NewJob {
            job_type: "upload".into(),
            owner_module: MODULE.into(),
            workspace_id: "personal".into(),
            payload_ref: "asset:2".into(),
            idempotency_key: key.into(),
            priority: 9,
            max_attempts: 3,
            dependencies: vec![first],
        };
        (setup.database)
            .write(move |tx| enqueue(tx, &SystemClock, &job))
            .unwrap()
    };
    let others = [after("b"), after("c")];
    let workers = setup.start(registry, options());
    assert_eq!(starts.recv_timeout(LONG).unwrap().id, first);
    // The other threads have looked, found nothing and gone to sleep.
    thread::sleep(Duration::from_millis(200));
    assert!(starts.try_recv().is_err());
    finish.send(Ok(Done::default())).unwrap();
    // Both, although neither ends: a sleeping thread has to take one.
    assert_eq!(starts.recv_timeout(LONG).unwrap().id, others[0]);
    assert_eq!(starts.recv_timeout(LONG).unwrap().id, others[1]);
    assert_eq!(setup.job(first).state, JobState::Completed);
    assert!(workers.stop(LONG));
}

#[test]
fn events_reach_every_consumer_and_a_failing_one_holds_nobody_back() {
    let setup = real();
    let mut registry = Registry::default();
    let write = |name: &'static str| {
        move |connection: &rusqlite::Connection, event: &qne_jobs::outbox::Event| {
            connection.execute(
                "INSERT INTO effect VALUES (?1, ?2)",
                [name, &event.event_id],
            )?;
            Ok(())
        }
    };
    registry.consumer("bad", |_, _| Err(ErrorClass::Transient));
    registry.consumer("habit", write("habit"));
    registry.consumer("goal", write("goal"));
    let workers = setup.start(registry, options());
    for id in ["a", "b", "c"] {
        (setup.database)
            .write(move |tx| publish(tx, &SystemClock, &event(id), &["bad", "habit", "goal"]))
            .unwrap();
        workers.wake();
    }
    for consumer in ["habit", "goal"] {
        until(|| (effects(&setup.database, consumer) == 3).then_some(()));
    }
    until(|| {
        let dead = setup.database.read(dead_letters).unwrap();
        (dead.len() == 3 && dead.iter().all(|letter| letter.consumer == "bad")).then_some(())
    });
    assert!(workers.stop(LONG));
    assert_eq!(effects(&setup.database, "habit"), 3);
}
