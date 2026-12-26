#![allow(clippy::unwrap_used)]

mod support;

use qne_jobs::{
    Backoff, ErrorClass, SCHEMA,
    outbox::{DeadLetter, Delivery, Event, EventKey, dead_letters, publish, redeliver},
};

use qne_storage::{Database, DatabaseKey};
use support::{EFFECTS, FixedClock, deliver, effects, event};
use tempfile::TempDir;

fn database() -> (TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::create(
        &dir.path().join("a.db"),
        &DatabaseKey::generate().unwrap(),
        &[SCHEMA, EFFECTS],
    )
    .unwrap();
    (dir, database)
}

fn key(event_id: &str) -> EventKey {
    let event = event(event_id);
    EventKey {
        workspace_id: event.workspace_id,
        source_module: event.source_module,
        event_id: event.event_id,
    }
}

#[test]
fn publishing_is_part_of_the_domain_transaction() {
    let (_dir, database) = database();
    let rolled_back: Result<(), qne_jobs::Error> = database.write(|tx| {
        publish(tx, &FixedClock(0), &event("e1"), &["habit"])?;
        Err(qne_jobs::Error::NotFound)
    });
    assert!(rolled_back.is_err());
    assert_eq!(deliver(&database, 0, "habit", Ok(())), None);
}

#[test]
fn an_event_id_is_delivered_once_per_consumer() {
    let (_dir, database) = database();
    for published in [true, false] {
        database
            .write(move |tx| {
                assert_eq!(
                    publish(tx, &FixedClock(0), &event("e1"), &["habit", "goal"])?,
                    published
                );
                Ok::<_, qne_jobs::Error>(())
            })
            .unwrap();
    }
    for consumer in ["habit", "goal"] {
        assert_eq!(
            deliver(&database, 0, consumer, Ok(())),
            Some(Delivery::Done)
        );
        assert_eq!(deliver(&database, 0, consumer, Ok(())), None);
        assert_eq!(effects(&database, consumer), 1);
    }
}

#[test]
fn a_failing_consumer_rolls_back_and_retries_with_backoff() {
    let (_dir, database) = database();
    database
        .write(|tx| publish(tx, &FixedClock(0), &event("e1"), &["habit"]))
        .unwrap();
    assert_eq!(
        deliver(&database, 0, "habit", Err(ErrorClass::Transient)),
        Some(Delivery::Retry)
    );
    assert_eq!(effects(&database, "habit"), 0);
    assert_eq!(deliver(&database, 0, "habit", Ok(())), None, "backing off");
    let later = Backoff::default().base.as_millis() as i64;
    assert_eq!(
        deliver(&database, later, "habit", Ok(())),
        Some(Delivery::Done)
    );
    assert_eq!(effects(&database, "habit"), 1);
}

#[test]
fn a_panicking_consumer_rolls_back_only_its_own_writes() {
    let (_dir, database) = database();
    let outcome = database
        .write(|tx| {
            publish(tx, &FixedClock(0), &event("e1"), &["habit"])?;
            qne_jobs::outbox::deliver_next(
                tx,
                &FixedClock(0),
                Backoff::default(),
                "habit",
                |connection, _| {
                    connection.execute("INSERT INTO effect VALUES ('habit', 'e1')", [])?;
                    panic!("deliberate test panic")
                },
            )
        })
        .unwrap();
    assert_eq!(outcome, Some((key("e1"), Delivery::Retry)));
    assert_eq!(effects(&database, "habit"), 0);
}

#[test]
fn exhausted_and_permanent_failures_become_dead_letters_that_can_be_redelivered() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            publish(tx, &FixedClock(0), &event("e1"), &["habit"])?;
            publish(tx, &FixedClock(0), &event("e2"), &["goal"])
        })
        .unwrap();
    assert_eq!(
        deliver(&database, 0, "goal", Err(ErrorClass::Permanent)),
        Some(Delivery::Dead)
    );
    // Ten attempts, each after the previous backoff has passed.
    for attempt in 1..=10 {
        let now = attempt * 1_000_000;
        let expected = if attempt < 10 {
            Delivery::Retry
        } else {
            Delivery::Dead
        };
        assert_eq!(
            deliver(&database, now, "habit", Err(ErrorClass::Transient)),
            Some(expected)
        );
    }
    let dead = database.read(dead_letters).unwrap();
    assert_eq!(
        dead,
        [("goal", "e2", "permanent"), ("habit", "e1", "transient")].map(
            |(consumer, event_id, error_class)| DeadLetter {
                consumer: consumer.into(),
                key: key(event_id),
                error_class: error_class.into(),
            }
        )
    );
    database
        .write(|tx| redeliver(tx, &FixedClock(0), "habit", &key("e1")))
        .unwrap();
    assert_eq!(deliver(&database, 0, "habit", Ok(())), Some(Delivery::Done));
    assert_eq!(effects(&database, "habit"), 1);
}

#[test]
fn an_event_id_is_scoped_to_its_workspace_and_module() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            let other_workspace = Event {
                workspace_id: "work".into(),
                ..event("e1")
            };
            let other_module = Event {
                source_module: "official.running".into(),
                ..event("e1")
            };
            for event in [event("e1"), other_workspace, other_module] {
                assert!(publish(tx, &FixedClock(0), &event, &["habit"])?);
                assert!(!publish(tx, &FixedClock(0), &event, &["habit"])?);
            }
            Ok::<_, qne_jobs::Error>(())
        })
        .unwrap();
    for _ in 0..3 {
        assert_eq!(deliver(&database, 0, "habit", Ok(())), Some(Delivery::Done));
    }
    assert_eq!(deliver(&database, 0, "habit", Ok(())), None);
    assert_eq!(effects(&database, "habit"), 3);
}

#[test]
fn the_publisher_timestamp_does_not_decide_when_delivery_is_due() {
    let (_dir, database) = database();
    database
        .write(|tx| {
            let ahead = Event {
                occurred_at: i64::MAX,
                ..event("e1")
            };
            publish(tx, &FixedClock(10), &ahead, &["habit"])
        })
        .unwrap();
    assert_eq!(deliver(&database, 9, "habit", Ok(())), None);
    assert_eq!(
        deliver(&database, 10, "habit", Ok(())),
        Some(Delivery::Done)
    );
}

#[test]
fn a_consumer_gets_events_in_the_order_they_were_published() {
    let (_dir, database) = database();
    // Neither the order of the names nor that of the consumers' other events.
    let names = ["c", "a", "d", "b"];
    for name in names {
        database
            .write(move |tx| publish(tx, &FixedClock(0), &event(name), &["goal", "habit"]))
            .unwrap();
        deliver(&database, 0, "goal", Ok(()));
    }
    for _ in names {
        deliver(&database, 0, "habit", Ok(()));
    }
    let order: Vec<String> = database
        .read(|connection| {
            let mut rows = connection
                .prepare("SELECT event_id FROM effect WHERE consumer = 'habit' ORDER BY rowid")?;
            let rows = rows.query_map([], |row| row.get(0))?;
            Ok::<_, qne_jobs::Error>(rows.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert_eq!(order, names);
}
