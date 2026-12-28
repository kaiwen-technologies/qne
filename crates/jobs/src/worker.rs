//! Runs jobs and delivers events on a few threads (ADR-0012).
//!
//! A handler runs outside any transaction and may be slow. It can be started again after a crash,
//! a lost lease or a retry, so an effect outside the database can repeat. What it writes through
//! [`Done::with`] commits together with the completion, and so applies once.

use std::{
    cell::Cell,
    ops::Deref,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use qne_storage::Database;
use rusqlite::{Connection, Transaction};

use crate::{
    Backoff, Clock, Error, ErrorClass, JobId, JobRecord, Lease, NewJob,
    outbox::{self, Event},
    queue::{self, Kind},
};

/// Even with nothing due, because the clock can jump.
const MAX_IDLE: Duration = Duration::from_secs(60);
const PURGE_EVERY: Duration = Duration::from_secs(3600);
/// Per transaction, so that others get their turn at writing.
const PURGE_STEP: u32 = 200;
/// After the database refused something.
const AFTER_ERROR: Duration = Duration::from_secs(5);

/// Owns the database, for example an open profile.
pub trait Store: Send + Sync + 'static {
    fn database(&self) -> &Database;
}

impl Store for Database {
    fn database(&self) -> &Database {
        self
    }
}

#[cfg(windows)]
impl Store for qne_storage::Profile {
    fn database(&self) -> &Database {
        Self::database(self)
    }
}

#[derive(Clone)]
pub struct Options {
    /// Jobs that run at the same time.
    pub threads: usize,
    /// Of those, how many may belong to one module.
    pub per_module: usize,
    /// How long a job stays claimed after its process died. Renewed three times in that time.
    pub lease: Duration,
    pub backoff: Backoff,
    /// How long finished jobs and events are kept, see [`crate::purge`]. `None` keeps them for ever.
    pub keep: Option<Duration>,
    /// Told what went wrong with the database. Never contains user data.
    pub on_error: Arc<dyn Fn(&Error) + Send + Sync>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threads: 4,
            per_module: 2,
            lease: Duration::from_secs(60),
            backoff: Backoff::default(),
            keep: None,
            on_error: Arc::new(|error| eprintln!("jobs: {error}")),
        }
    }
}

/// Why a handler did not finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Class(ErrorClass),
    /// The service said when to come back.
    RetryAfter(Duration),
    /// The handler ended early because [`Attempt::should_stop`] said so.
    Stopped,
}

impl From<ErrorClass> for Failure {
    fn from(class: ErrorClass) -> Self {
        Self::Class(class)
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Class(error.into())
    }
}

type Effect = Box<dyn FnOnce(&mut Transaction<'_>) -> Result<(), Error> + Send>;

/// A finished job.
#[derive(Default)]
pub struct Done(Option<Effect>);

impl Done {
    /// `effect` commits together with the completion, or not at all.
    pub fn with(
        effect: impl FnOnce(&mut Transaction<'_>) -> Result<(), Error> + Send + 'static,
    ) -> Self {
        Self(Some(Box::new(effect)))
    }
}

type Handler = dyn Fn(&Attempt) -> Result<Done, Failure> + Send + Sync;
type Consumer = dyn Fn(&Delivery<'_>, &Event) -> Result<(), ErrorClass> + Send + Sync;
type SharedClock = Arc<dyn Clock + Send + Sync>;

/// What can be run. Jobs and events for anything else wait.
#[derive(Default)]
pub struct Registry {
    kinds: Vec<Kind>,
    handlers: Vec<Arc<Handler>>,
    open: Vec<Open>,
    consumers: Vec<(Arc<str>, Arc<Consumer>)>,
}

/// One job type of modules that come and go.
struct Open {
    job_type: String,
    at_once: usize,
    modules: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    handler: Arc<Handler>,
}

impl Registry {
    /// Runs the jobs of this type for whichever modules `modules` names at the moment. Those of the
    /// others wait. Call [`Workers::wake`] when it would name more. It must not use the database.
    ///
    /// No more than `at_once` run together, so that slow ones leave threads for other types.
    pub fn jobs_of(
        &mut self,
        job_type: &str,
        at_once: usize,
        modules: impl Fn() -> Vec<String> + Send + Sync + 'static,
        handler: impl Fn(&Attempt) -> Result<Done, Failure> + Send + Sync + 'static,
    ) {
        self.open.push(Open {
            job_type: job_type.into(),
            at_once,
            modules: Box::new(modules),
            handler: Arc::new(handler),
        });
    }

    fn kinds(&self, running: &[String]) -> Vec<Kind> {
        let count = |open: &Open| running.iter().filter(|t| **t == open.job_type).count();
        let free = self.open.iter().filter(|open| count(open) < open.at_once);
        let open = free.flat_map(|open| {
            (open.modules)().into_iter().map(|owner_module| Kind {
                owner_module,
                job_type: open.job_type.clone(),
            })
        });
        self.kinds.iter().cloned().chain(open).collect()
    }

    /// Runs the jobs of this type that this module enqueued. The first handler counts.
    pub fn job(
        &mut self,
        owner_module: &str,
        job_type: &str,
        handler: impl Fn(&Attempt) -> Result<Done, Failure> + Send + Sync + 'static,
    ) {
        self.kinds.push(Kind {
            owner_module: owner_module.into(),
            job_type: job_type.into(),
        });
        self.handlers.push(Arc::new(handler));
    }

    /// Handles the events for `consumer`. It runs on the database's writer thread, so it must be
    /// short and write only through [`Delivery`]; anything slow is a job that it enqueues.
    pub fn consumer(
        &mut self,
        consumer: &str,
        handler: impl Fn(&Delivery<'_>, &Event) -> Result<(), ErrorClass> + Send + Sync + 'static,
    ) {
        self.consumers.push((consumer.into(), Arc::new(handler)));
    }

    fn handler(&self, job: &JobRecord) -> Option<&Arc<Handler>> {
        let found = (self.kinds.iter())
            .position(|k| k.owner_module == job.owner_module && k.job_type == job.job_type);
        let open = || self.open.iter().find(|open| open.job_type == job.job_type);
        found.map_or_else(
            || open().map(|open| &open.handler),
            |at| self.handlers.get(at),
        )
    }
}

/// The transaction that handles one event. Everything in it is undone if the consumer fails.
pub struct Delivery<'a> {
    connection: &'a Connection,
    clock: &'a SharedClock,
    enqueued: &'a Cell<bool>,
}

impl Delivery<'_> {
    pub fn enqueue(&self, job: &NewJob) -> Result<JobId, Error> {
        self.enqueued.set(true);
        queue::enqueue_within(self.connection, self.clock, job)
    }

    pub fn publish(&self, event: &Event, consumers: &[&str]) -> Result<bool, Error> {
        outbox::publish_within(self.connection, self.clock, event, consumers)
    }
}

impl Deref for Delivery<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.connection
    }
}

/// One run of a job.
pub struct Attempt {
    job: JobRecord,
    lease: Lease,
    shared: Arc<Shared>,
    progress: AtomicU8,
    stop: Flag,
}

impl Attempt {
    /// Holds the checkpoint of an earlier attempt, if there is one.
    pub fn job(&self) -> &JobRecord {
        &self.job
    }

    /// The user cancelled the job, Qne is closing, or the lease was lost. The handler should end
    /// soon with [`Failure::Stopped`]: the lease is not renewed any more.
    pub fn should_stop(&self) -> bool {
        *self.stop.lock()
    }

    /// Sleeps, but not longer than the handler should run. Returns [`Self::should_stop`].
    pub fn wait(&self, time: Duration) -> bool {
        self.stop.wait(time)
    }

    /// In percent. Stored with the next renewal of the lease.
    pub fn progress(&self, percent: u8) {
        self.progress.store(percent.min(100), Ordering::Relaxed);
    }

    /// Stores where the next attempt can go on: an opaque position, not content.
    pub fn checkpoint(&self, position: &str) -> Result<(), Error> {
        let position = position.to_owned();
        let (lease, clock) = (self.lease, Arc::clone(&self.shared.clock));
        (self.shared.store.database())
            .write(move |tx| queue::checkpoint(tx, &clock, &lease, &position))
    }

    /// Writes only while this attempt still holds the job, so a newer one is never overwritten.
    pub fn write<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Transaction<'_>) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let (lease, clock) = (self.lease, Arc::clone(&self.shared.clock));
        let value = self.shared.store.database().write(move |tx| {
            queue::check(tx, &clock, &lease)?;
            operation(tx)
        })?;
        // It may have enqueued a job or published an event.
        self.shared.work.call();
        Ok(value)
    }
}

/// Set once, and wakes whoever sleeps on it.
#[derive(Default)]
struct Flag(Mutex<bool>, Condvar);

impl Flag {
    fn lock(&self) -> MutexGuard<'_, bool> {
        lock(&self.0)
    }

    fn set(&self) {
        *self.lock() = true;
        self.1.notify_all();
    }

    fn wait(&self, time: Duration) -> bool {
        let wait = self.1.wait_timeout_while(self.lock(), time, |set| !*set);
        *wait.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Counts calls, so that one between looking for work and sleeping is not missed.
#[derive(Default)]
struct Signal(Mutex<u64>, Condvar);

impl Signal {
    fn count(&self) -> u64 {
        *lock(&self.0)
    }

    fn call(&self) {
        *lock(&self.0) += 1;
        self.1.notify_all();
    }

    fn wait(&self, seen: u64, time: Duration) {
        let wait = (self.1).wait_timeout_while(lock(&self.0), time, |count| *count == seen);
        drop(wait);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Shared {
    store: Arc<dyn Store>,
    clock: SharedClock,
    options: Options,
    registry: Registry,
    running: Mutex<Vec<Arc<Attempt>>>,
    /// Held from looking at `running` until the claimed job is in it.
    claiming: Mutex<()>,
    /// There may be something to do.
    work: Signal,
    /// An attempt ended, or everything should, or a job may have been cancelled.
    ended: Signal,
    renew_now: AtomicBool,
    stopping: AtomicBool,
}

/// Takes an attempt off the list, whatever happens to its thread.
struct Running<'a>(&'a Shared, Arc<Attempt>);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        lock(&self.0.running).retain(|other| !Arc::ptr_eq(other, &self.1));
        self.0.ended.call();
        // For jobs that depend on this one, or that its module had to wait with.
        self.0.work.call();
    }
}

/// Running threads. Dropping this asks them to end, but does not wait.
pub struct Workers {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Workers {
    pub fn start(
        store: Arc<dyn Store>,
        clock: Arc<dyn Clock + Send + Sync>,
        registry: Registry,
        options: Options,
    ) -> Result<Self, Error> {
        let threads = options.threads;
        let shared = Arc::new(Shared {
            store,
            clock,
            options,
            registry,
            running: Mutex::default(),
            claiming: Mutex::default(),
            work: Signal::default(),
            ended: Signal::default(),
            renew_now: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
        });
        // Threads that were started end with `workers` if a later one cannot be.
        let mut workers = Self {
            shared,
            threads: Vec::new(),
        };
        workers.spawn("qne-job-leases", |shared| shared.renew_leases())?;
        workers.spawn("qne-events", |shared| shared.deliver_events())?;
        for _ in 0..threads.max(1) {
            workers.spawn("qne-job", Shared::run_jobs)?;
        }
        Ok(workers)
    }

    fn spawn(&mut self, name: &str, run: fn(&Arc<Shared>)) -> Result<(), Error> {
        let shared = Arc::clone(&self.shared);
        let thread = thread::Builder::new().name(name.into());
        let thread = thread
            .spawn(move || run(&shared))
            .map_err(qne_storage::Error::Io)?;
        self.threads.push(thread);
        Ok(())
    }

    /// Call this after every change to jobs or events that did not come from a handler: a new one,
    /// a cancelled or resumed one, or when the network is back.
    pub fn wake(&self) {
        self.shared.work.call();
        // This is also how a running job learns that it was cancelled.
        self.shared.renew_now.store(true, Ordering::SeqCst);
        self.shared.ended.call();
    }

    /// Asks every handler to end and waits for at most `grace`. Jobs that end with
    /// [`Failure::Stopped`] are queued again without using up an attempt.
    ///
    /// Returns `false` if a handler is still running. It keeps the store open until it ends or the
    /// process does. Its lease is not renewed, so the job is claimed again when that has expired.
    pub fn stop(mut self, grace: Duration) -> bool {
        self.request_stop();
        let end = Instant::now() + grace;
        for thread in self.threads.drain(..) {
            while !thread.is_finished() {
                if Instant::now() >= end {
                    return false;
                }
                thread::sleep(Duration::from_millis(5));
            }
            let _ = thread.join();
        }
        true
    }

    fn request_stop(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        for attempt in &*lock(&self.shared.running) {
            attempt.stop.set();
        }
        self.shared.work.call();
        self.shared.ended.call();
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.request_stop();
    }
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn run_jobs(self: &Arc<Self>) {
        loop {
            let seen = self.work.count();
            if self.stopping() {
                return;
            }
            let now = self.clock.now_ms();
            match self.claim() {
                Ok(Some(attempt)) => self.run(&attempt),
                Ok(None) => {
                    let kinds = self.kinds();
                    let database = self.store.database();
                    let next = database.read(|connection| queue::next_due(connection, &kinds, now));
                    self.work.wait(seen, self.idle(next));
                }
                Err(error) => self.work.wait(seen, self.refused(&error)),
            }
        }
    }

    /// What can be started now.
    fn kinds(&self) -> Vec<Kind> {
        let running: Vec<_> = (lock(&self.running).iter())
            .map(|attempt| attempt.job.job_type.clone())
            .collect();
        self.registry.kinds(&running)
    }

    fn claim(self: &Arc<Self>) -> Result<Option<Arc<Attempt>>, Error> {
        let clock = Arc::clone(&self.clock);
        let Options {
            per_module,
            lease,
            backoff,
            ..
        } = self.options;
        let _claiming = lock(&self.claiming);
        let kinds = self.kinds();
        // One that lost its lease is due again, but not before its handler here has ended.
        let here: Vec<_> = lock(&self.running).iter().map(|a| a.lease.job()).collect();
        let claimed = self.store.database().write(move |tx| {
            queue::claim_for(tx, &clock, backoff, lease, &kinds, per_module, &here)
        })?;
        Ok(claimed.map(|(lease, job)| {
            let attempt = Arc::new(Attempt {
                progress: AtomicU8::new(job.progress),
                job,
                lease,
                shared: Arc::clone(self),
                stop: Flag::default(),
            });
            lock(&self.running).push(Arc::clone(&attempt));
            attempt
        }))
    }

    /// How long to sleep. What is due already but was not taken waits for another job to end, and
    /// that calls `work`.
    fn idle(&self, next: Result<Option<i64>, Error>) -> Duration {
        match next {
            Ok(Some(at)) => {
                let wait = at.saturating_sub(self.clock.now_ms());
                Duration::from_millis(u64::try_from(wait).unwrap_or(0)).min(MAX_IDLE)
            }
            Ok(None) => MAX_IDLE,
            Err(error) => self.refused(&error),
        }
    }

    fn refused(&self, error: &Error) -> Duration {
        self.report(error);
        AFTER_ERROR
    }

    /// A thread must not end because this panics.
    fn report(&self, error: &Error) {
        let _ = catch_unwind(AssertUnwindSafe(|| (self.options.on_error)(error)));
    }

    fn run(&self, attempt: &Arc<Attempt>) {
        let _running = Running(self, Arc::clone(attempt));
        // After it is in the list, so that one of the two sees the other.
        if self.stopping() {
            attempt.stop.set();
            if let Err(error) = self.finish(attempt, Err(Failure::Stopped)) {
                self.report(&error);
            }
            return;
        }
        let handler = self.registry.handler(&attempt.job);
        let result = handler.map_or(Err(Failure::Class(ErrorClass::Permanent)), |handler| {
            catch_unwind(AssertUnwindSafe(|| handler(attempt)))
                .unwrap_or(Err(Failure::Class(ErrorClass::Transient)))
        });
        if let Err(error) = self.finish(attempt, result) {
            // The lease ends by itself, and then the job is tried again.
            self.report(&error);
        }
    }

    fn finish(&self, attempt: &Attempt, result: Result<Done, Failure>) -> Result<(), Error> {
        let (lease, clock) = (attempt.lease, Arc::clone(&self.clock));
        let database = self.store.database();
        let failure = match result {
            Ok(Done(effect)) => {
                let done = database.write(move |tx| {
                    // First, so that nothing is written for a job that belongs to another attempt.
                    queue::complete(tx, &clock, &lease)?;
                    effect.map_or(Ok(()), |effect| effect(tx))
                });
                match done {
                    Err(Error::LeaseLost) | Ok(()) => return done,
                    Err(error) => {
                        self.report(&error);
                        error.into()
                    }
                }
            }
            // Otherwise it would start again at once, for ever.
            Err(Failure::Stopped) if !attempt.should_stop() => {
                Failure::Class(ErrorClass::Transient)
            }
            Err(failure) => failure,
        };
        let (clock, backoff) = (Arc::clone(&self.clock), self.options.backoff);
        database.write(move |tx| {
            let (class, after) = match failure {
                Failure::Stopped => return queue::release(tx, &clock, &lease),
                Failure::Class(class) => (class, None),
                Failure::RetryAfter(time) => (ErrorClass::Transient, Some(time)),
            };
            queue::fail(tx, &clock, &lease, class, backoff, after).map(|_| ())
        })
    }

    /// Keeps the running jobs claimed, stores their progress, and tells them to stop. One that was
    /// told to is not renewed any more, so that a handler that does not listen loses its job.
    fn renew_leases(&self) {
        let every = self.options.lease / 3;
        let mut next = Instant::now() + every;
        loop {
            let seen = self.ended.count();
            if self.stopping() {
                return;
            }
            let wait = next.saturating_duration_since(Instant::now());
            if !self.renew_now.swap(false, Ordering::SeqCst) && !wait.is_zero() {
                self.ended.wait(seen, wait);
                continue;
            }
            next = Instant::now() + every;
            let mut running = lock(&self.running).clone();
            running.retain(|attempt| !attempt.should_stop());
            if running.is_empty() {
                continue;
            }
            if let Err(error) = self.renew(&running) {
                self.report(&error);
            }
        }
    }

    fn renew(&self, running: &[Arc<Attempt>]) -> Result<(), Error> {
        let leases: Vec<_> = (running.iter())
            .map(|attempt| (attempt.lease, attempt.progress.load(Ordering::Relaxed)))
            .collect();
        let (clock, time) = (Arc::clone(&self.clock), self.options.lease);
        let stop: Vec<bool> = self.store.database().write(move |tx| {
            let renewed = leases.into_iter().map(|(lease, progress)| {
                match queue::heartbeat(tx, &clock, &lease, time, progress) {
                    Err(Error::LeaseLost) => Ok(true),
                    other => other,
                }
            });
            renewed.collect::<Result<_, _>>()
        })?;
        for (attempt, _) in running.iter().zip(stop).filter(|(_, stop)| *stop) {
            attempt.stop.set();
        }
        Ok(())
    }

    fn deliver_events(&self) {
        let names: Vec<_> = (self.registry.consumers.iter())
            .map(|(name, _)| name.to_string())
            .collect();
        let mut purge_at = Instant::now();
        loop {
            let seen = self.work.count();
            let now = self.clock.now_ms();
            let mut delivered = false;
            // One each, so that a busy consumer does not hold back the others.
            for (name, handler) in &self.registry.consumers {
                if self.stopping() {
                    return;
                }
                match self.deliver(name, handler) {
                    Ok(found) => delivered |= found,
                    Err(error) => {
                        self.work.wait(seen, self.refused(&error));
                    }
                }
            }
            if self.stopping() {
                return;
            }
            // One step at a time, so that neither events nor old work wait for the other.
            let mut purged = false;
            if let Some(keep) = self.options.keep
                && Instant::now() >= purge_at
            {
                purged = self.purge(keep);
                if !purged {
                    purge_at = Instant::now() + PURGE_EVERY;
                }
            }
            if !delivered && !purged {
                let next = self.store.database();
                let next = next.read(|connection| outbox::next_due(connection, &names, now));
                self.work.wait(seen, self.idle(next));
            }
        }
    }

    /// Whether there may be more to remove.
    fn purge(&self, keep: Duration) -> bool {
        let clock = Arc::clone(&self.clock);
        let removed =
            (self.store.database()).write(move |tx| crate::purge(tx, &clock, keep, PURGE_STEP));
        removed.map_or_else(
            |error| {
                self.report(&error);
                false
            },
            |removed| removed > 0,
        )
    }

    fn deliver(&self, name: &Arc<str>, handler: &Arc<Consumer>) -> Result<bool, Error> {
        let (name, handler) = (Arc::clone(name), Arc::clone(handler));
        let (clock, backoff) = (Arc::clone(&self.clock), self.options.backoff);
        let (found, enqueued) = self.store.database().write(move |tx| {
            let enqueued = Cell::new(false);
            let found = outbox::deliver_next(tx, &clock, backoff, &name, |connection, event| {
                let delivery = Delivery {
                    connection,
                    clock: &clock,
                    enqueued: &enqueued,
                };
                handler(&delivery, event)
            })?;
            Ok::<_, Error>((found.is_some(), enqueued.get()))
        })?;
        if enqueued {
            self.work.call();
        }
        Ok(found)
    }
}
