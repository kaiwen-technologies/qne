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
    Backoff, Clock, Error, ErrorClass, JobId, JobRecord, JobState, MAX_OPEN_JOBS, NewJob, SCHEMA,
    SystemClock, cancel, enqueue, get,
    outbox::{dead_letters, publish, redeliver},
    resume,
    worker::{Attempt, Delivery, Done, Failure, Options, Registry, Workers},
};
use qne_storage::{Database, DatabaseKey};

use support::{EFFECTS, effects, event};

const MODULE: &str = "official.gallery";
const LONG: Duration = Duration::from_secs(20);

struct Setup {
    database: Arc<Database>,
    clock: Arc<dyn Clock + Send + Sync>,
    /// What the workers reported.
    errors: Arc<Mutex<Vec<String>>>,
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
        errors: Arc::default(),
        _dir: dir,
    }
}

fn real() -> Setup {
    setup(Arc::new(SystemClock))
}

fn options() -> Options {
    Options {
        backoff: Backoff {
            base: Duration::from_millis(2),
            cap: Duration::from_millis(20),
        },
        ..Options::default()
    }
}

impl Setup {
    fn start(&self, registry: Registry, mut options: Options) -> Workers {
        let errors = Arc::clone(&self.errors);
        // Its own panics must not matter either.
        options.on_error = Arc::new(move |error| {
            errors.lock().unwrap().push(error.to_string());
            panic!("reported: {error}");
        });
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

/// A test that expects an error takes it out.
impl Drop for Setup {
    fn drop(&mut self) {
        let errors = self.errors.lock().map(|errors| errors.clone());
        if !thread::panicking() {
            assert_eq!(errors.unwrap(), [""; 0]);
        }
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
    let workers = setup.start(registry, options());
    assert_eq!(setup.reaches(id, JobState::Completed).attempt, 3);
    assert_eq!(std::mem::take(&mut *setup.errors.lock().unwrap()).len(), 2);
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
    let errors = std::mem::take(&mut *setup.errors.lock().unwrap());
    assert_eq!(errors, [Error::LeaseLost.to_string()]);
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
        move |connection: &Delivery<'_>, event: &qne_jobs::outbox::Event| {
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

/// Blocks until it is sent something, whatever it is told. Counts how many run at once.
fn deaf(
    most: &Arc<AtomicUsize>,
) -> (
    impl Fn(&Attempt) -> Result<Done, Failure> + Send + Sync + use<>,
    Receiver<()>,
    Sender<()>,
) {
    let (started, starts) = channel();
    let (end, ends) = channel();
    let (ends, now, most) = (Mutex::new(ends), AtomicUsize::new(0), Arc::clone(most));
    let handler = move |_: &Attempt| {
        most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        started.send(()).unwrap();
        let _ = ends.lock().unwrap().recv();
        now.fetch_sub(1, Ordering::SeqCst);
        Ok(effect("done"))
    };
    (handler, starts, end)
}

#[test]
fn a_cancelled_job_ends_even_if_its_handler_does_not_listen() {
    let setup = real();
    let (handler, starts, end) = deaf(&Arc::default());
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", handler);
    let id = setup.add(MODULE, "upload", "a");
    let options = Options {
        lease: Duration::from_millis(300),
        ..options()
    };
    let workers = setup.start(registry, options);
    starts.recv_timeout(LONG).unwrap();
    setup.cancel(id);
    workers.wake();
    setup.reaches(id, JobState::Cancelled);
    // Its key is free again.
    let again = setup.add(MODULE, "upload", "a");
    assert_ne!(again, id);
    workers.wake();
    end.send(()).unwrap();
    starts.recv_timeout(LONG).unwrap();
    end.send(()).unwrap();
    setup.reaches(again, JobState::Completed);
    assert_eq!(effects(&setup.database, "done"), 1);
    assert!(workers.stop(LONG));
    let errors = std::mem::take(&mut *setup.errors.lock().unwrap());
    assert_eq!(errors, [Error::LeaseLost.to_string()]);
}

#[test]
fn a_handler_left_behind_loses_its_job_to_the_next_start() {
    let setup = real();
    let (handler, starts, end) = deaf(&Arc::default());
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", handler);
    let id = setup.add(MODULE, "upload", "a");
    let short = Options {
        lease: Duration::from_millis(300),
        ..options()
    };
    let workers = setup.start(registry, short);
    starts.recv_timeout(LONG).unwrap();
    assert!(!workers.stop(Duration::from_millis(10)));
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", |_| Ok(effect("done")));
    let workers = setup.start(registry, options());
    setup.reaches(id, JobState::Completed);
    end.send(()).unwrap();
    until(|| (!setup.errors.lock().unwrap().is_empty()).then_some(()));
    let errors = std::mem::take(&mut *setup.errors.lock().unwrap());
    assert_eq!(errors, [Error::LeaseLost.to_string()]);
    assert_eq!(effects(&setup.database, "done"), 1);
    assert!(workers.stop(LONG));
}

/// The clock jumps while a job runs, as when the computer wakes up.
#[test]
fn a_job_never_runs_twice_at_once() {
    let clock = Arc::new(ManualClock::default());
    let setup = setup(Arc::clone(&clock) as _);
    let most = Arc::default();
    let (handler, starts, end) = deaf(&most);
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", handler);
    let id = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    starts.recv_timeout(LONG).unwrap();
    clock.0.fetch_add(3_600_000, Ordering::SeqCst);
    workers.wake();
    setup.reaches(id, JobState::RetryScheduled);
    clock.0.fetch_add(3_600_000, Ordering::SeqCst);
    workers.wake();
    assert!(starts.recv_timeout(Duration::from_millis(300)).is_err());
    end.send(()).unwrap();
    starts.recv_timeout(LONG).unwrap();
    end.send(()).unwrap();
    setup.reaches(id, JobState::Completed);
    assert_eq!(most.load(Ordering::SeqCst), 1);
    assert_eq!(effects(&setup.database, "done"), 1);
    assert!(workers.stop(LONG));
    let errors = std::mem::take(&mut *setup.errors.lock().unwrap());
    assert_eq!(errors, [Error::LeaseLost.to_string()]);
}

fn follow_up() -> NewJob {
    NewJob {
        job_type: "follow-up".into(),
        owner_module: MODULE.into(),
        workspace_id: "personal".into(),
        payload_ref: "asset:1".into(),
        idempotency_key: "f".into(),
        priority: 0,
        max_attempts: 3,
        dependencies: Vec::new(),
    }
}

#[test]
fn a_job_starts_one_while_it_runs() {
    let setup = real();
    let (told, tells) = channel();
    let mut registry = Registry::default();
    registry.job(MODULE, "follow-up", move |_| {
        told.send(()).unwrap();
        Ok(Done::default())
    });
    let tells = Mutex::new(tells);
    registry.job(MODULE, "upload", move |attempt| {
        // The other threads have gone to sleep.
        attempt.wait(Duration::from_millis(200));
        attempt.write(|tx| enqueue(tx, &SystemClock, &follow_up()))?;
        let told = tells.lock().unwrap().recv_timeout(LONG);
        told.map(|()| effect("done"))
            .map_err(|_| Failure::Class(ErrorClass::Permanent))
    });
    let id = setup.add(MODULE, "upload", "a");
    let workers = setup.start(registry, options());
    until(|| Some(setup.job(id)).filter(|job| job.state != JobState::Running && job.attempt > 0));
    assert_eq!(setup.job(id).state, JobState::Completed);
    assert!(workers.stop(LONG));
}

#[test]
fn a_consumer_starts_a_job_and_events_without_a_consumer_wait() {
    let setup = real();
    let (told, tells) = channel();
    let mut registry = Registry::default();
    registry.job(MODULE, "follow-up", move |_| {
        told.send(()).unwrap();
        Ok(Done::default())
    });
    let failed = AtomicUsize::new(0);
    registry.consumer("habit", move |delivery, _| {
        delivery.enqueue(&follow_up())?;
        delivery.publish(&event("b"), &["goal"])?;
        // Both are undone the first time.
        match failed.fetch_add(1, Ordering::SeqCst) {
            0 => Err(ErrorClass::Transient),
            _ => Ok(()),
        }
    });
    let workers = setup.start(registry, options());
    thread::sleep(Duration::from_millis(100));
    (setup.database)
        .write(|tx| publish(tx, &SystemClock, &event("a"), &["habit"]))
        .unwrap();
    workers.wake();
    tells.recv_timeout(LONG).unwrap();
    assert!(workers.stop(LONG));
    let waiting = setup.database.read(|connection| {
        let sql = "SELECT consumer || event_id || attempts FROM inbox WHERE state = 'pending'";
        let mut rows = connection.prepare(sql)?;
        let rows = rows.query_map([], |row| row.get::<_, String>(0))?;
        Ok::<_, Error>(rows.collect::<Result<Vec<_>, _>>()?)
    });
    assert_eq!(waiting.unwrap(), ["goalb0"]);
}

#[test]
fn finished_jobs_are_removed_only_if_a_time_is_set() {
    for keep in [None, Some(Duration::ZERO)] {
        let setup = real();
        let mut registry = Registry::default();
        registry.job(MODULE, "upload", |_| Ok(Done::default()));
        let id = setup.add(MODULE, "upload", "a");
        let workers = setup.start(registry, options());
        setup.reaches(id, JobState::Completed);
        assert!(workers.stop(LONG));

        let workers = setup.start(Registry::default(), Options { keep, ..options() });
        let gone = || {
            setup
                .database
                .read(|connection| get(connection, id))
                .is_err()
        };
        if keep.is_some() {
            until(|| gone().then_some(()));
        } else {
            thread::sleep(Duration::from_millis(100));
            assert!(!gone());
        }
        assert!(workers.stop(LONG));
    }
}

/// More than one step has to go, although an event is always due.
#[test]
fn a_backlog_is_removed_while_events_keep_coming() {
    let setup = real();
    (setup.database)
        .write(|tx| {
            for i in 0..450 {
                let job = NewJob {
                    idempotency_key: format!("old {i}"),
                    ..follow_up()
                };
                enqueue(tx, &SystemClock, &job)?;
            }
            tx.execute("UPDATE job SET state = 'completed'", [])?;
            publish(tx, &SystemClock, &event("0"), &["echo"])
        })
        .unwrap();
    let mut registry = Registry::default();
    registry.consumer("echo", |delivery, received| {
        let next = received.event_id.parse::<u64>().unwrap() + 1;
        delivery.publish(&event(&next.to_string()), &["echo"])?;
        Ok(())
    });
    let keep = Some(Duration::ZERO);
    let workers = setup.start(registry, Options { keep, ..options() });
    until(|| {
        let left = setup.database.read(|connection| {
            let count = "SELECT count(*) FROM job";
            Ok::<_, Error>(connection.query_row(count, [], |row| row.get::<_, i64>(0))?)
        });
        (left.unwrap() == 0).then_some(())
    });
    assert!(workers.stop(LONG));
}

/// Jobs are looked up one kind at a time, and that must not show.
#[test]
fn the_order_holds_across_kinds_of_jobs() {
    let manual = Arc::new(ManualClock::default());
    let setup = setup(manual.clone());
    let kinds = ["a", "b", "c"];
    // The most urgent first, then the one that is due longest, whatever was added first.
    let expected = ["3 c", "3 a", "2 b", "1 c", "1 a", "0 b"];
    for (due, name) in [
        (5, "1 a"),
        (0, "0 b"),
        (3, "3 c"),
        (1, "1 c"),
        (2, "2 b"),
        (4, "3 a"),
    ] {
        manual.0.store(due, Ordering::SeqCst);
        let (priority, kind) = name.split_once(' ').unwrap();
        let job = NewJob {
            job_type: kind.into(),
            priority: priority.parse().unwrap(),
            payload_ref: name.into(),
            idempotency_key: name.into(),
            ..follow_up()
        };
        let clock = Arc::clone(&setup.clock);
        (setup.database)
            .write(move |tx| enqueue(tx, &clock, &job))
            .unwrap();
    }
    manual.0.store(10, Ordering::SeqCst);
    let mut registry = Registry::default();
    let order = Arc::new(Mutex::new(Vec::new()));
    for kind in kinds {
        let order = Arc::clone(&order);
        registry.job(MODULE, kind, move |attempt| {
            order
                .lock()
                .unwrap()
                .push(attempt.job().payload_ref.clone());
            Ok(Done::default())
        });
    }
    let threads = 1;
    let workers = setup.start(
        registry,
        Options {
            threads,
            ..options()
        },
    );
    until(|| (order.lock().unwrap().len() == expected.len()).then_some(()));
    assert!(workers.stop(LONG));
    assert_eq!(*order.lock().unwrap(), expected);
}

/// The limit is on the file of this database only; the disk is not touched.
#[test]
fn a_full_disk_loses_nothing_and_work_goes_on_when_there_is_room() {
    let setup = real();
    (setup.database)
        .write(|tx| {
            tx.execute_batch("CREATE TABLE big (value BLOB NOT NULL) STRICT;")?;
            let pages: i64 = tx.query_row("PRAGMA page_count", [], |row| row.get(0))?;
            tx.query_row(
                &format!("PRAGMA max_page_count = {}", pages + 20),
                [],
                |_| Ok(()),
            )?;
            Ok::<_, Error>(())
        })
        .unwrap();
    let mut registry = Registry::default();
    registry.job(MODULE, "upload", |_| {
        Ok(Done::with(|tx| {
            tx.execute("INSERT INTO effect VALUES ('half', 'x')", [])?;
            tx.execute("INSERT INTO big VALUES (zeroblob(1000000))", [])?;
            Ok(())
        }))
    });
    let id = setup.add(MODULE, "upload", "a");
    // As often as it takes.
    (setup.database)
        .write(|tx| Ok::<_, Error>(tx.execute("UPDATE job SET max_attempts = 1000000", [])?))
        .unwrap();
    let workers = setup.start(registry, options());
    until(|| (setup.errors.lock().unwrap().len() >= 3).then_some(()));
    assert_ne!(setup.job(id).state, JobState::Completed);
    assert_eq!(effects(&setup.database, "half"), 0, "all or nothing");
    (setup.database)
        .write(|tx| {
            tx.query_row("PRAGMA max_page_count = 1000000", [], |_| Ok(()))?;
            Ok::<_, Error>(())
        })
        .unwrap();
    setup.reaches(id, JobState::Completed);
    assert_eq!(effects(&setup.database, "half"), 1);
    assert!(workers.stop(LONG));
    for error in setup.errors.lock().unwrap().drain(..) {
        assert!(error.contains("full"), "{error}");
    }
}

/// Fills the queue of the module up to its limit with copies of a job that nothing runs.
fn fill(setup: &Setup) {
    setup.add(MODULE, "never", "never");
    let copy =
        "INSERT INTO job (job_type, owner_module, workspace_id, payload_ref, state, priority,
             max_attempts, next_attempt_at, idempotency_key, created_at, updated_at)
         WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n
             WHERE i < ?1 - (SELECT count(*) FROM job))
         SELECT job_type, owner_module, workspace_id, payload_ref, state, 0, 3, 0, 'n' || i, 0, 0
         FROM n, job WHERE job_type = 'never'";
    (setup.database)
        .write(move |tx| Ok::<_, Error>(tx.execute(copy, [MAX_OPEN_JOBS])?))
        .unwrap();
}

/// Jobs that can only end by adding others would try for ever, and with them what they do outside.
#[test]
fn a_full_queue_neither_loses_work_nor_repeats_it_for_ever() {
    let setup = real();
    let id = setup.add(MODULE, "split", "split");
    (setup.database)
        .write(|tx| publish(tx, &SystemClock, &event("e"), &["timeline"]))
        .unwrap();
    fill(&setup);
    let mut registry = Registry::default();
    let runs = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&runs);
    registry.job(MODULE, "split", move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        // Ending the job makes room for one, but not for both.
        Ok(Done::with(|tx| {
            for part in ["part 1", "part 2"] {
                let idempotency_key = part.into();
                let part = NewJob {
                    idempotency_key,
                    ..follow_up()
                };
                enqueue(tx, &SystemClock, &part)?;
            }
            Ok(())
        }))
    });
    registry.consumer("timeline", |delivery, _| {
        delivery.enqueue(&follow_up())?;
        Ok(())
    });
    let started = Instant::now();
    let workers = setup.start(registry, options());
    setup.reaches(id, JobState::Failed);
    let attempts = 3;
    assert_eq!(runs.load(Ordering::SeqCst), attempts as usize);
    assert!(
        started.elapsed() >= options().backoff.cap * (attempts - 1),
        "the longest delay"
    );
    let letters = || (setup.database).read(dead_letters).unwrap();
    until(|| (letters().len() == 1).then_some(()));
    let count = |job_type: &'static str| {
        let sql = "SELECT count(*) FROM job WHERE job_type = ?1";
        let count = |c: &rusqlite::Connection| c.query_row(sql, [job_type], |row| row.get(0));
        (setup.database)
            .read(|c| Ok::<i64, Error>(count(c)?))
            .unwrap()
    };
    assert_eq!(count("follow-up"), 0, "all or nothing");

    // Nothing is lost: with room, the user can let both go on.
    let letter = letters().remove(0);
    (setup.database)
        .write(move |tx| {
            tx.execute(
                "UPDATE job SET state = 'cancelled' WHERE job_type = 'never'",
                [],
            )?;
            resume(tx, &SystemClock, id)?;
            redeliver(tx, &SystemClock, &letter.consumer, &letter.key)
        })
        .unwrap();
    workers.wake();
    setup.reaches(id, JobState::Completed);
    until(|| (count("follow-up") == 3).then_some(()));
    assert!(workers.stop(LONG));
    for error in setup.errors.lock().unwrap().drain(..) {
        assert!(error.contains("too many jobs"), "{error}");
    }
}

#[test]
fn modules_that_come_and_go_run_only_while_they_are_named() {
    let setup = real();
    let named = Arc::new(Mutex::new(Vec::<String>::new()));
    let modules = Arc::clone(&named);
    let (handler, starts, finish) = held();
    let mut registry = Registry::default();
    let current = move || modules.lock().unwrap().clone();
    registry.jobs_of("load", 1, current, handler);
    registry.job(MODULE, "other", |_| Ok(Done::default()));
    let first = setup.add("test.one", "load", "a");
    let second = setup.add("test.two", "load", "a");
    let workers = setup.start(registry, options());
    // Something else ran, so the others had their chance.
    let other = setup.add(MODULE, "other", "a");
    workers.wake();
    setup.reaches(other, JobState::Completed);
    assert!(starts.try_recv().is_err());

    *named.lock().unwrap() = vec!["test.two".into()];
    workers.wake();
    assert_eq!(starts.recv_timeout(LONG).unwrap().id, second);
    // Only one at once, but other types go on.
    *named.lock().unwrap() = vec!["test.one".into(), "test.two".into()];
    let other = setup.add(MODULE, "other", "b");
    workers.wake();
    setup.reaches(other, JobState::Completed);
    assert!(starts.try_recv().is_err());
    finish.send(Ok(Done::default())).unwrap();
    assert_eq!(starts.recv_timeout(LONG).unwrap().id, first);
    finish.send(Ok(Done::default())).unwrap();
    setup.reaches(first, JobState::Completed);
    assert!(workers.stop(LONG));
}
