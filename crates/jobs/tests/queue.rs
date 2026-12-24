#![allow(clippy::unwrap_used)]

use std::{
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};

use qne_jobs::{
    Backoff, Clock, Error, ErrorClass, JobId, JobState, Lease, NewJob, SCHEMA, acknowledge_cancel,
    cancel, checkpoint, claim, complete, enqueue, fail, get, heartbeat, network_restored, pause,
    recover_expired, resume,
};
use qne_storage::{Database, DatabaseKey};
use rusqlite::Transaction;

const LEASE: Duration = Duration::from_secs(30);

struct ManualClock(AtomicI64);

impl ManualClock {
    fn advance(&self, by: Duration) {
        self.0.fetch_add(by.as_millis() as i64, Ordering::Relaxed);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Runs `test` in one write transaction on a new database.
fn scenario(test: impl FnOnce(&Transaction<'_>, &ManualClock) + Send + 'static) {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::create(
        &dir.path().join("a.db"),
        &DatabaseKey::generate().unwrap(),
        &[SCHEMA],
    )
    .unwrap();
    database
        .write(|tx| {
            test(tx, &ManualClock(AtomicI64::new(1_000_000)));
            Ok::<_, Error>(())
        })
        .unwrap();
}

fn job(key: &str) -> NewJob {
    NewJob {
        job_type: "upload".into(),
        owner_module: "official.gallery".into(),
        workspace_id: "personal".into(),
        payload_ref: "asset:1".into(),
        idempotency_key: key.into(),
        priority: 0,
        max_attempts: 3,
        dependencies: Vec::new(),
    }
}

fn add(tx: &Transaction<'_>, clock: &ManualClock, job: NewJob) -> JobId {
    enqueue(tx, clock, &job).unwrap()
}

fn next(tx: &Transaction<'_>, clock: &ManualClock) -> Option<Lease> {
    claim(tx, clock, Backoff::default(), LEASE)
        .unwrap()
        .map(|(lease, _)| lease)
}

fn state(tx: &Transaction<'_>, id: JobId) -> JobState {
    get(tx, id).unwrap().state
}

#[test]
fn an_idempotency_key_enqueues_once() {
    scenario(|tx, clock| {
        let first = add(tx, clock, job("a"));
        assert_eq!(add(tx, clock, job("a")), first);
        let elsewhere = NewJob {
            workspace_id: "other".into(),
            ..job("a")
        };
        assert_ne!(add(tx, clock, elsewhere), first);
        let other_type = NewJob {
            job_type: "thumbnail".into(),
            ..job("a")
        };
        assert_ne!(add(tx, clock, other_type), first);
    });
}

#[test]
fn claims_by_priority_and_waits_for_dependencies() {
    scenario(|tx, clock| {
        let low = add(tx, clock, job("low"));
        let first = add(
            tx,
            clock,
            NewJob {
                priority: 1,
                ..job("first")
            },
        );
        let dependent = add(
            tx,
            clock,
            NewJob {
                priority: 9,
                dependencies: vec![first],
                ..job("dependent")
            },
        );
        let lease = next(tx, clock).unwrap();
        assert_eq!(lease.job(), first);
        complete(tx, clock, &lease).unwrap();
        assert_eq!(next(tx, clock).unwrap().job(), dependent);
        assert_eq!(next(tx, clock).unwrap().job(), low);
        assert!(next(tx, clock).is_none());
    });
}

#[test]
fn cancelling_a_dependency_cancels_its_dependents() {
    scenario(|tx, clock| {
        let first = add(tx, clock, job("first"));
        let second = add(
            tx,
            clock,
            NewJob {
                dependencies: vec![first],
                ..job("second")
            },
        );
        cancel(tx, clock, first).unwrap();
        assert!(next(tx, clock).is_none());
        assert_eq!(state(tx, second), JobState::Cancelled);
    });
}

#[test]
fn transient_failures_back_off_then_fail_for_good() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        for (attempt, ceiling) in [(1, 2_000), (2, 4_000)] {
            let lease = next(tx, clock).unwrap();
            let state = fail(
                tx,
                clock,
                &lease,
                ErrorClass::Transient,
                Backoff::default(),
                None,
            )
            .unwrap();
            assert_eq!(state, JobState::RetryScheduled);
            let record = get(tx, id).unwrap();
            assert_eq!(record.attempt, attempt);
            let delay = record.next_attempt_at - clock.now_ms();
            assert!((ceiling / 2..=ceiling).contains(&delay), "{delay}");
            assert!(next(tx, clock).is_none(), "not due yet");
            clock.advance(Duration::from_millis(delay as u64));
        }
        let lease = next(tx, clock).unwrap();
        let state = fail(
            tx,
            clock,
            &lease,
            ErrorClass::Transient,
            Backoff::default(),
            None,
        )
        .unwrap();
        assert_eq!(state, JobState::Failed);
        resume(tx, clock, id).unwrap();
        assert_eq!(get(tx, id).unwrap().attempt, 0);
        assert!(next(tx, clock).is_some());
    });
}

#[test]
fn retry_after_replaces_the_backoff() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        let lease = next(tx, clock).unwrap();
        let hour = Duration::from_secs(3600);
        fail(
            tx,
            clock,
            &lease,
            ErrorClass::Transient,
            Backoff::default(),
            Some(hour),
        )
        .unwrap();
        assert_eq!(
            get(tx, id).unwrap().next_attempt_at,
            clock.now_ms() + 3_600_000
        );
        clock.advance(hour - Duration::from_millis(1));
        assert!(next(tx, clock).is_none());
        clock.advance(Duration::from_millis(1));
        assert!(next(tx, clock).is_some());
    });
}

#[test]
fn network_and_auth_waits_do_not_use_up_attempts() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        let lease = next(tx, clock).unwrap();
        let fail_as =
            |lease: &Lease, class| fail(tx, clock, lease, class, Backoff::default(), None).unwrap();
        assert_eq!(
            fail_as(&lease, ErrorClass::Network),
            JobState::WaitingNetwork
        );
        assert!(next(tx, clock).is_none());
        assert_eq!(network_restored(tx, clock).unwrap(), 1);

        let lease = next(tx, clock).unwrap();
        assert_eq!(fail_as(&lease, ErrorClass::Auth), JobState::AuthRequired);
        assert_eq!(network_restored(tx, clock).unwrap(), 0);
        resume(tx, clock, id).unwrap();

        let lease = next(tx, clock).unwrap();
        assert_eq!(get(tx, id).unwrap().attempt, 1);
        assert_eq!(fail_as(&lease, ErrorClass::Permanent), JobState::Failed);
        assert_eq!(
            get(tx, id).unwrap().error_class.as_deref(),
            Some("permanent")
        );
    });
}

#[test]
fn an_expired_lease_is_recovered_with_its_checkpoint_and_fences_the_old_worker() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        let stale = next(tx, clock).unwrap();
        checkpoint(tx, clock, &stale, "part:7").unwrap();

        clock.advance(LEASE - Duration::from_millis(1));
        assert!(!heartbeat(tx, clock, &stale, LEASE, 40).unwrap());
        clock.advance(LEASE - Duration::from_millis(1));
        assert_eq!(recover_expired(tx, clock, Backoff::default()).unwrap(), 0);

        clock.advance(Duration::from_millis(1));
        assert!(matches!(complete(tx, clock, &stale), Err(Error::LeaseLost)));
        assert_eq!(recover_expired(tx, clock, Backoff::default()).unwrap(), 1);
        let record = get(tx, id).unwrap();
        assert_eq!(record.state, JobState::RetryScheduled);
        assert_eq!(record.error_class.as_deref(), Some("lease_expired"));
        assert_eq!(record.checkpoint.as_deref(), Some("part:7"));
        assert_eq!(record.progress, 40);

        clock.advance(Duration::from_secs(2));
        let fresh = next(tx, clock).unwrap();
        assert!(matches!(
            heartbeat(tx, clock, &stale, LEASE, 90),
            Err(Error::LeaseLost)
        ));
        complete(tx, clock, &fresh).unwrap();
        assert_eq!(state(tx, id), JobState::Completed);
    });
}

#[test]
fn a_job_that_keeps_losing_its_worker_ends_up_failed() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        for _ in 0..3 {
            assert!(next(tx, clock).is_some());
            clock.advance(LEASE);
            recover_expired(tx, clock, Backoff::default()).unwrap();
            clock.advance(Backoff::default().cap);
        }
        assert_eq!(state(tx, id), JobState::Failed);
        assert!(next(tx, clock).is_none());
    });
}

#[test]
fn cancellation_is_immediate_when_idle_and_cooperative_when_running() {
    scenario(|tx, clock| {
        let idle = add(tx, clock, job("idle"));
        cancel(tx, clock, idle).unwrap();
        assert_eq!(state(tx, idle), JobState::Cancelled);
        assert!(matches!(resume(tx, clock, idle), Err(Error::InvalidState)));

        let running = add(tx, clock, job("running"));
        let lease = next(tx, clock).unwrap();
        assert!(matches!(
            acknowledge_cancel(tx, clock, &lease),
            Err(Error::InvalidState)
        ));
        cancel(tx, clock, running).unwrap();
        assert_eq!(state(tx, running), JobState::Running);
        assert!(heartbeat(tx, clock, &lease, LEASE, 0).unwrap());
        acknowledge_cancel(tx, clock, &lease).unwrap();
        assert_eq!(state(tx, running), JobState::Cancelled);

        let abandoned = add(tx, clock, job("abandoned"));
        next(tx, clock).unwrap();
        cancel(tx, clock, abandoned).unwrap();
        clock.advance(LEASE);
        recover_expired(tx, clock, Backoff::default()).unwrap();
        assert_eq!(state(tx, abandoned), JobState::Cancelled);
    });
}

#[test]
fn a_paused_job_is_not_claimed() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        pause(tx, clock, id).unwrap();
        assert!(next(tx, clock).is_none());
        resume(tx, clock, id).unwrap();
        assert!(next(tx, clock).is_some());
        assert!(matches!(pause(tx, clock, id), Err(Error::InvalidState)));
    });
}

#[test]
fn oversized_references_are_refused() {
    scenario(|tx, clock| {
        let content = NewJob {
            payload_ref: "x".repeat(513),
            ..job("a")
        };
        assert!(enqueue(tx, clock, &content).is_err());
    });
}

#[test]
fn a_cancelled_job_releases_its_idempotency_key_as_do_its_dependents() {
    scenario(|tx, clock| {
        let child = |parent| NewJob {
            dependencies: vec![parent],
            ..job("child")
        };
        let parent = add(tx, clock, job("parent"));
        let first_child = add(tx, clock, child(parent));
        let grandchild = |of| NewJob {
            dependencies: vec![of],
            ..job("grandchild")
        };
        let first_grandchild = add(tx, clock, grandchild(first_child));
        cancel(tx, clock, parent).unwrap();

        // Re-enqueued before anything was claimed.
        let again = add(tx, clock, job("parent"));
        let child_again = add(tx, clock, child(again));
        let grandchild_again = add(tx, clock, grandchild(child_again));
        assert_ne!(again, parent);
        assert_ne!(child_again, first_child);
        assert_ne!(grandchild_again, first_grandchild);
        assert_eq!(state(tx, first_grandchild), JobState::Cancelled);

        let lease = next(tx, clock).unwrap();
        complete(tx, clock, &lease).unwrap();
        assert_eq!(
            add(tx, clock, job("parent")),
            again,
            "completed keeps its key"
        );
    });
}

#[test]
fn a_key_whose_job_is_being_cancelled_is_refused_until_it_stops() {
    scenario(|tx, clock| {
        let id = add(tx, clock, job("a"));
        let lease = next(tx, clock).unwrap();
        cancel(tx, clock, id).unwrap();
        assert!(matches!(
            enqueue(tx, clock, &job("a")),
            Err(Error::CancelPending(pending)) if pending == id
        ));
        acknowledge_cancel(tx, clock, &lease).unwrap();
        assert_ne!(add(tx, clock, job("a")), id);
    });
}
