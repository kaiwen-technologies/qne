//! `cargo run --release --locked -p qne-storage --example bench`
//!
//! "plain" is the same SQLCipher build with no key, not a stock SQLite build.
#![allow(clippy::unwrap_used)]

use std::{
    path::Path,
    time::{Duration, Instant},
};

use qne_storage::{Database, DatabaseKey, Error, Schema};
use rusqlite::Connection;

const SCHEMA: Schema = Schema {
    owner: "bench",
    migrations: &["CREATE TABLE item (id INTEGER PRIMARY KEY, body TEXT NOT NULL) STRICT;"],
};
const BODY: &str = "Bugün koşu antrenmanı tamamlandı, haftalık hedefe iki gün kaldı.";
// A fixed throwaway key.
const KEY: &str =
    "PRAGMA key = \"x'000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f'\";";

fn open(path: &Path, encrypted: bool) -> Connection {
    let connection = Connection::open(path).unwrap();
    if encrypted {
        connection.execute_batch(KEY).unwrap();
    }
    connection
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;")
        .unwrap();
    connection
}

fn sample(times: usize, mut operation: impl FnMut()) -> Vec<Duration> {
    let mut samples: Vec<_> = (0..times)
        .map(|_| {
            let start = Instant::now();
            operation();
            start.elapsed()
        })
        .collect();
    samples.sort();
    samples
}

fn report(name: &str, mode: &str, samples: &[Duration]) {
    let at = |percent: usize| {
        samples[(samples.len() * percent).div_ceil(100) - 1].as_secs_f64() * 1000.0
    };
    println!(
        "{name:<34} {mode:<10} n={:<4} p50={:>9.3} p95={:>9.3} p99={:>9.3} ms",
        samples.len(),
        at(50),
        at(95),
        at(99)
    );
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let probe = open(&dir.path().join("probe.db"), true);
    for pragma in [
        "cipher_version",
        "cipher_provider",
        "cipher_provider_version",
    ] {
        let value: String = probe
            .query_row(&format!("PRAGMA {pragma}"), [], |row| row.get(0))
            .unwrap();
        println!("{pragma} = {value}");
    }

    for (mode, encrypted) in [("plain", false), ("encrypted", true)] {
        let path = dir.path().join(format!("{mode}.db"));
        let connection = open(&path, encrypted);
        connection.execute_batch(SCHEMA.migrations[0]).unwrap();
        connection
            .execute_batch("CREATE VIRTUAL TABLE doc USING fts5(body);")
            .unwrap();

        let commits = sample(500, || {
            connection
                .execute("INSERT INTO item (body) VALUES (?1)", [BODY])
                .unwrap();
        });
        report("insert + commit (FULL sync)", mode, &commits);

        let batches = sample(20, || {
            let transaction = connection.unchecked_transaction().unwrap();
            {
                let mut insert = transaction
                    .prepare_cached("INSERT INTO item (body) VALUES (?1)")
                    .unwrap();
                for _ in 0..10_000 {
                    insert.execute([BODY]).unwrap();
                }
            }
            transaction.commit().unwrap();
        });
        report("10 000 inserts, one transaction", mode, &batches);

        // 100 000 documents; one in a thousand holds each searched term.
        let transaction = connection.unchecked_transaction().unwrap();
        {
            let mut insert = transaction
                .prepare("INSERT INTO doc (body) VALUES (?1)")
                .unwrap();
            for n in 0..100_000 {
                insert
                    .execute([format!("{BODY} terim{} belge {n}", n % 1000)])
                    .unwrap();
            }
        }
        transaction.commit().unwrap();
        drop(connection);

        let opens = sample(50, || {
            let connection = open(&path, encrypted);
            connection
                .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
                .unwrap();
        });
        report("open + first read", mode, &opens);

        // Reads, and when encrypted authenticates and decrypts, every page of the documents.
        let scans = sample(20, || {
            open(&path, encrypted)
                .query_row(
                    "SELECT count(*) FROM doc_content WHERE length(c0) > 0",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap();
        });
        report("scan 100k documents, new conn.", mode, &scans);

        let mut term = 0;
        let search = |connection: &Connection, term: usize| {
            let found = connection
                .prepare_cached("SELECT rowid FROM doc WHERE doc MATCH ?1 ORDER BY rank LIMIT 20")
                .unwrap()
                .query_map([format!("terim{term}")], |row| row.get::<_, i64>(0))
                .unwrap()
                .count();
            assert_eq!(found, 20);
        };
        // A new connection each time, so SQLite's page cache starts empty. The OS cache is warm.
        let cold = sample(100, || {
            term += 7;
            search(&open(&path, encrypted), term);
        });
        report("FTS top-20 of 100k, new connection", mode, &cold);
        let warm_connection = open(&path, encrypted);
        search(&warm_connection, 1);
        let warm = sample(200, || search(&warm_connection, 1));
        report("FTS top-20 of 100k, warm", mode, &warm);
    }

    let key = DatabaseKey::generate().unwrap();
    let database = Database::create(&dir.path().join("writer.db"), &key, &[SCHEMA]).unwrap();
    let writes = sample(500, || {
        database
            .write(|transaction| {
                transaction.execute("INSERT INTO item (body) VALUES (?1)", [BODY])?;
                Ok::<_, Error>(())
            })
            .unwrap();
    });
    report("Database::write, one insert", "encrypted", &writes);
    drop(database);
    let opens = sample(30, || {
        drop(Database::open(&dir.path().join("writer.db"), &key, &[SCHEMA]).unwrap());
    });
    report("Database::open + close", "encrypted", &opens);

    #[cfg(windows)]
    {
        let profile = dir.path().join("profile");
        drop(qne_storage::Profile::create(&profile, "bench passphrase", &[SCHEMA]).unwrap());
        let recoveries = sample(20, || {
            drop(qne_storage::Profile::recover(&profile, "bench passphrase", &[SCHEMA]).unwrap());
        });
        report("Profile::recover (Argon2id)", "encrypted", &recoveries);
    }
}
