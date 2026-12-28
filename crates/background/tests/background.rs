#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use qne_background::{
    Error, FETCH, MAX_FETCHES, MAX_SCHEDULED, NOTIFY, NewFetch, NewNotification, Notification,
    SCHEMA, cancel_fetch, cancel_notification, erase, fetch, fetch_failed, finish_fetch, get_fetch,
    mark_read, modules, notify, purge, remove_shown, show, shown, unread,
};
use qne_core::ModuleId;
use qne_jobs::{Clock, ErrorClass, JobRecord, Lease};
use qne_storage::{Database, DatabaseKey};
use rusqlite::Transaction;

#[derive(Clone, Default)]
struct Time(Arc<AtomicI64>);

impl Clock for Time {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

struct Setup {
    database: Database,
    time: Time,
    _dir: tempfile::TempDir,
}

const LEASE: Duration = Duration::from_secs(60);

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let key = DatabaseKey::generate().unwrap();
    let schemas = [qne_jobs::SCHEMA, SCHEMA];
    Setup {
        database: Database::create(&dir.path().join("a.db"), &key, &schemas).unwrap(),
        time: Time::default(),
        _dir: dir,
    }
}

fn module(id: &str) -> ModuleId {
    id.parse().unwrap()
}

fn note(key: Option<&str>, title: &str, at: Option<i64>) -> NewNotification {
    NewNotification {
        key: key.map(Into::into),
        title: title.into(),
        body: "text".into(),
        at,
    }
}

fn request(key: &str, url: &str) -> NewFetch {
    NewFetch {
        key: key.into(),
        url: url.into(),
        headers: BTreeMap::from([("accept".into(), "text/plain".into())]),
        at: None,
    }
}

impl Setup {
    fn write<T: Send + 'static, E: From<qne_storage::Error> + Send + 'static>(
        &self,
        change: impl FnOnce(&Transaction<'_>, &Time) -> Result<T, E> + Send + 'static,
    ) -> Result<T, E> {
        let time = self.time.clone();
        self.database.write(move |tx| change(tx, &time))
    }

    fn at(&self, now: i64) {
        self.time.0.store(now, Ordering::SeqCst);
    }

    fn claim(&self) -> Option<(Lease, JobRecord)> {
        self.write(|tx, time| qne_jobs::claim(tx, time, qne_jobs::Backoff::default(), LEASE))
            .unwrap()
    }

    /// Does what is due, as the app does it.
    fn run(&self) -> Vec<Notification> {
        let mut found = Vec::new();
        while let Some((lease, job)) = self.claim() {
            assert_eq!(job.job_type, NOTIFY);
            let id = job.payload_ref.parse().unwrap();
            found.extend(
                self.write(move |tx, time| {
                    qne_jobs::complete(tx, time, &lease)?;
                    show(tx, time, id)
                })
                .unwrap(),
            );
        }
        found
    }

    fn titles(&self) -> Vec<String> {
        let found = self.database.read(|c| shown(c, 100)).unwrap();
        found.into_iter().map(|n| n.title).collect()
    }
}

#[test]
fn a_notification_waits_for_its_time_and_can_be_replaced_or_cancelled() {
    let setup = setup();
    let one = module("test.one");
    setup
        .write(move |tx, time| {
            notify(tx, time, &one, &note(Some("a"), "first", Some(100)))?;
            notify(tx, time, &one, &note(Some("a"), "replaced", Some(200)))?;
            notify(tx, time, &one, &note(Some("b"), "cancelled", Some(200)))?;
            cancel_notification(tx, &one, "b")?;
            cancel_notification(tx, &one, "never there")?;
            // Another module cannot touch it.
            cancel_notification(tx, &module("test.two"), "a")?;
            notify(tx, time, &one, &note(None, "now", None))
        })
        .unwrap();
    let now = setup.run();
    assert_eq!(now.len(), 1);
    assert_eq!((now[0].title.as_str(), now[0].missed), ("now", false));
    setup.at(199);
    assert!(setup.run().is_empty());
    setup.at(200);
    let later = setup.run();
    assert_eq!((later[0].title.as_str(), later[0].shown), ("replaced", 200));
    assert_eq!(setup.titles(), ["replaced", "now"]);
    // The key is free again, and what was shown is not touched by it.
    setup
        .write(|tx, time| {
            let one = module("test.one");
            notify(tx, time, &one, &note(Some("a"), "again", Some(300)))?;
            cancel_notification(tx, &one, "a")
        })
        .unwrap();
    assert_eq!(setup.titles(), ["replaced", "now"]);
}

#[test]
fn late_ones_are_missed_but_a_time_in_the_past_means_now() {
    let setup = setup();
    setup.at(1_000_000);
    setup
        .write(|tx, time| {
            let one = module("test.one");
            notify(tx, time, &one, &note(None, "past", Some(5)))?;
            notify(tx, time, &one, &note(None, "due", Some(1_000_100)))
        })
        .unwrap();
    assert!(!setup.run()[0].missed);
    setup.at(1_000_100 + 60_001);
    assert!(setup.run()[0].missed);
}

#[test]
fn text_and_numbers_are_limited() {
    let setup = setup();
    for bad in [
        note(None, " ", None),
        note(None, &"ı".repeat(101), None),
        NewNotification {
            body: "x".repeat(501),
            ..note(None, "a", None)
        },
    ] {
        let refused = setup.write(move |tx, time| notify(tx, time, &module("test.one"), &bad));
        assert!(matches!(refused, Err(Error::Invalid)));
    }
    let many = setup.write(|tx, time| {
        for _ in 0..MAX_SCHEDULED {
            notify(tx, time, &module("test.one"), &note(None, "a", Some(9)))?;
        }
        notify(tx, time, &module("test.two"), &note(None, "a", Some(9)))?;
        notify(tx, time, &module("test.one"), &note(None, "a", Some(9)))
    });
    assert!(matches!(many, Err(Error::Full)));
    let many = setup.write(|tx, time| {
        for n in 0..MAX_FETCHES {
            fetch(tx, time, &module("test.one"), &request(&n.to_string(), "u"))?;
        }
        // Replacing one needs no room.
        fetch(tx, time, &module("test.one"), &request("0", "u"))?;
        fetch(tx, time, &module("test.one"), &request("more", "u"))
    });
    assert!(matches!(many, Err(Error::Full)));
}

#[test]
fn reading_and_removing_leave_what_came_later() {
    let setup = setup();
    for title in ["1", "2", "3"] {
        setup
            .write(move |tx, time| notify(tx, time, &module("test.one"), &note(None, title, None)))
            .unwrap();
        setup.run();
    }
    let ids: Vec<_> = setup.database.read(|c| shown(c, 10)).unwrap();
    let ids: Vec<_> = ids.iter().map(|n| n.id).collect();
    let unread_now = || setup.database.read(unread).unwrap();
    assert_eq!(unread_now(), 3);
    let second = ids[1];
    setup.write(move |tx, _| mark_read(tx, second)).unwrap();
    assert_eq!(unread_now(), 1);
    setup
        .write(move |tx, _| remove_shown(tx, second, true))
        .unwrap();
    assert_eq!(setup.titles(), ["3"]);
    setup
        .write(move |tx, _| remove_shown(tx, second, true))
        .unwrap();
    assert_eq!(setup.titles(), ["3"]);
    let last = ids[0];
    setup
        .write(move |tx, _| remove_shown(tx, last, false))
        .unwrap();
    assert!(setup.titles().is_empty());
}

#[test]
fn old_ones_are_removed_but_never_scheduled_ones() {
    let setup = setup();
    setup
        .write(|tx, time| {
            notify(tx, time, &module("test.one"), &note(None, "old", None))?;
            notify(
                tx,
                time,
                &module("test.one"),
                &note(None, "later", Some(5000)),
            )
        })
        .unwrap();
    setup.run();
    let old = |keep| setup.write(move |tx, time| purge(tx, time, Duration::from_millis(keep)));
    setup.at(1000);
    assert_eq!(old(1001).unwrap(), 0);
    assert_eq!(old(1000).unwrap(), 1);
    setup.at(5000);
    assert_eq!(setup.run()[0].title, "later");
}

#[test]
fn a_request_is_known_until_it_ends_and_one_that_failed_can_be_repeated() {
    let setup = setup();
    let one = module("test.one");
    let ask = |url: &'static str| {
        setup
            .write(move |tx, time| fetch(tx, time, &module("test.one"), &request("k", url)))
            .unwrap();
    };
    let state = || setup.database.read(|c| fetch_failed(c, &one, "k")).unwrap();
    assert_eq!(state(), None);
    ask("first");
    let (old, job) = setup.claim().unwrap();
    assert_eq!(job.job_type, FETCH);
    let old_row: i64 = job.payload_ref.parse().unwrap();
    // Replaced while it runs: what it brings no longer counts.
    ask("second");
    let gone = setup.database.read(move |c| get_fetch(c, old_row));
    assert_eq!(gone.unwrap(), None);
    let (lease, job) = setup.claim().unwrap();
    let row: i64 = job.payload_ref.parse().unwrap();
    let found = setup.database.read(move |c| get_fetch(c, row));
    let found = found.unwrap().unwrap();
    assert_eq!((found.url.as_str(), found.headers.len()), ("second", 1));
    assert_eq!(state(), Some(false));
    let fail = |lease: Lease| {
        setup.write(move |tx, time| {
            let backoff = qne_jobs::Backoff::default();
            qne_jobs::fail(tx, time, &lease, ErrorClass::Permanent, backoff, None)
        })
    };
    assert!(matches!(fail(old), Err(qne_jobs::Error::LeaseLost)));
    fail(lease).unwrap();
    assert_eq!(state(), Some(true));
    ask("third");
    assert_eq!(state(), Some(false));
    let (lease, job) = setup.claim().unwrap();
    let row = job.payload_ref.parse().unwrap();
    setup
        .write(move |tx, time| {
            qne_jobs::complete(tx, time, &lease)?;
            finish_fetch(tx, row)
        })
        .unwrap();
    assert_eq!(state(), None);
    ask("fourth");
    setup
        .write(|tx, _| cancel_fetch(tx, &module("test.one"), "k"))
        .unwrap();
    assert_eq!(state(), None);
    assert!(setup.claim().is_none());
}

#[test]
fn erasing_a_module_leaves_the_others() {
    let setup = setup();
    setup
        .write(|tx, time| {
            for id in ["test.one", "test.two"] {
                notify(tx, time, &module(id), &note(None, id, None))?;
                notify(tx, time, &module(id), &note(None, id, Some(50)))?;
                fetch(tx, time, &module(id), &request("k", "u"))?;
            }
            erase(tx, &module("test.one"))
        })
        .unwrap();
    setup.at(50);
    let mut owners = Vec::new();
    while let Some((lease, job)) = setup.claim() {
        owners.push(job.owner_module);
        setup
            .write(move |tx, time| qne_jobs::complete(tx, time, &lease))
            .unwrap();
    }
    assert_eq!(owners, ["test.two"; 3]);
}

#[test]
fn replacing_and_cancelling_leave_no_jobs_behind() {
    let setup = setup();
    setup
        .write(|tx, time| {
            let one = module("test.one");
            for _ in 0..50 {
                notify(tx, time, &one, &note(Some("a"), "a", Some(9)))?;
                fetch(tx, time, &one, &request("k", "u"))?;
            }
            let jobs = || tx.query_row("SELECT count(*) FROM job", [], |row| row.get::<_, i64>(0));
            assert_eq!(jobs()?, 2);
            assert_eq!(modules(tx)?, [one.clone()].into());
            cancel_notification(tx, &one, "a")?;
            cancel_fetch(tx, &one, "k")?;
            assert_eq!(jobs()?, 0);
            assert!(modules(tx)?.is_empty());
            Ok::<_, Error>(())
        })
        .unwrap();
}
