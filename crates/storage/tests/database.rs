#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, sync::Arc, thread};

use qne_storage::{Database, DatabaseKey, Error, Schema};
use rusqlite::Connection;

const NOTES: Schema = Schema {
    owner: "notes",
    migrations: &["CREATE TABLE note (id INTEGER PRIMARY KEY, body TEXT NOT NULL) STRICT;"],
};
const MARKER: &str = "PLAINTEXT-MARKER-4f1c";

fn insert(database: &Database, body: &'static str) {
    database
        .write(move |tx| {
            tx.execute("INSERT INTO note (body) VALUES (?1)", [body])?;
            Ok::<_, Error>(())
        })
        .unwrap();
}

fn count(database: &Database, table: &'static str) -> i64 {
    database
        .read(|connection| {
            Ok::<_, Error>(connection.query_row(
                &format!("SELECT count(*) FROM {table}"),
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap()
}

fn contains(path: &Path, needle: &str) -> bool {
    fs::read(path)
        .unwrap()
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn neither_the_database_nor_the_wal_contains_plaintext() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let wal = dir.path().join("a.db-wal");

    // Control: the same search does find the marker in an unkeyed database.
    let plain = dir.path().join("plain.db");
    let connection = Connection::open(&plain).unwrap();
    connection
        .execute_batch(&format!(
            "CREATE TABLE t (body); INSERT INTO t VALUES ('{MARKER}');"
        ))
        .unwrap();
    assert!(contains(&plain, MARKER));

    let database = Database::create(&path, &DatabaseKey::generate().unwrap(), &[NOTES]).unwrap();
    insert(&database, MARKER);
    assert!(fs::metadata(&wal).unwrap().len() > 0);
    for file in [&path, &wal] {
        assert!(!contains(file, MARKER));
        assert!(!contains(file, "CREATE TABLE"));
    }
    drop(database);
    assert!(!contains(&path, MARKER));
    assert!(!contains(&path, "SQLite format 3"));
}

#[test]
fn a_wrong_key_or_missing_file_never_yields_a_new_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let key = DatabaseKey::generate().unwrap();
    let missing = Database::open(&path, &key, &[NOTES]);
    assert!(matches!(missing, Err(Error::NotFound)));
    assert!(!path.exists());

    insert(&Database::create(&path, &key, &[NOTES]).unwrap(), "kept");
    let before = fs::read(&path).unwrap();
    let wrong = Database::open(&path, &DatabaseKey::generate().unwrap(), &[NOTES]);
    assert!(matches!(wrong, Err(Error::KeyRejected)));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(matches!(
        Database::create(&path, &key, &[NOTES]),
        Err(Error::AlreadyExists)
    ));
    assert_eq!(
        count(&Database::open(&path, &key, &[NOTES]).unwrap(), "note"),
        1
    );

    let empty = dir.path().join("empty.db");
    fs::write(&empty, b"").unwrap();
    assert!(matches!(
        Database::open(&empty, &key, &[NOTES]),
        Err(Error::KeyRejected)
    ));
}

#[test]
fn connections_use_wal_and_enforce_foreign_keys_and_readers_cannot_write() {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::create(
        &dir.path().join("a.db"),
        &DatabaseKey::generate().unwrap(),
        &[NOTES],
    )
    .unwrap();
    database
        .write(|tx| {
            let journal: String = tx.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
            let foreign_keys: i64 = tx.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
            let timeout: i64 = tx.query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
            // 2 is FULL.
            let synchronous: i64 = tx.query_row("PRAGMA synchronous", [], |r| r.get(0))?;
            assert_eq!(
                (journal.as_str(), synchronous, foreign_keys, timeout),
                ("wal", 2, 1, 5000)
            );
            Ok::<_, Error>(())
        })
        .unwrap();
    let denied = database.read(|connection| {
        connection.execute("INSERT INTO note (body) VALUES ('x')", [])?;
        Ok::<_, Error>(())
    });
    assert!(denied.is_err());
}

#[test]
fn a_failed_migration_leaves_the_previous_version_intact() {
    const BROKEN: Schema = Schema {
        owner: "notes",
        migrations: &[
            NOTES.migrations[0],
            "ALTER TABLE note ADD COLUMN title TEXT; INSERT INTO note (body) VALUES ('migrated');",
            "THIS IS NOT SQL;",
        ],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let key = DatabaseKey::generate().unwrap();
    insert(&Database::create(&path, &key, &[NOTES]).unwrap(), "kept");

    assert!(matches!(
        Database::open(&path, &key, &[BROKEN]),
        Err(Error::Sqlite(_))
    ));

    // The old build still opens it, and the second migration left no trace.
    let database = Database::open(&path, &key, &[NOTES]).unwrap();
    assert_eq!(count(&database, "note"), 1);
    assert_eq!(count(&database, "pragma_table_info('note')"), 2);
}

#[test]
fn rebuilding_a_parent_table_keeps_its_children_and_orphans_are_refused() {
    const PARENT: &str = "CREATE TABLE parent (id INTEGER PRIMARY KEY) STRICT;
         CREATE TABLE child (parent_id INTEGER NOT NULL
             REFERENCES parent (id) ON DELETE CASCADE) STRICT;
         INSERT INTO parent VALUES (1);
         INSERT INTO child VALUES (1);";
    const REBUILD: &str = "CREATE TABLE parent_new (id INTEGER PRIMARY KEY, name TEXT) STRICT;
         INSERT INTO parent_new (id) SELECT id FROM parent;
         DROP TABLE parent;
         ALTER TABLE parent_new RENAME TO parent;";
    const BEFORE: Schema = Schema {
        owner: "tree",
        migrations: &[PARENT],
    };
    const AFTER: Schema = Schema {
        owner: "tree",
        migrations: &[PARENT, REBUILD],
    };
    const ORPHANING: Schema = Schema {
        owner: "tree",
        migrations: &[PARENT, REBUILD, "DELETE FROM parent;"],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let key = DatabaseKey::generate().unwrap();
    drop(Database::create(&path, &key, &[BEFORE]).unwrap());

    let database = Database::open(&path, &key, &[AFTER]).unwrap();
    assert_eq!(count(&database, "child"), 1);
    drop(database);

    assert!(matches!(
        Database::open(&path, &key, &[ORPHANING]),
        Err(Error::ForeignKeyViolation)
    ));
    let database = Database::open(&path, &key, &[AFTER]).unwrap();
    assert_eq!(
        (count(&database, "parent"), count(&database, "child")),
        (1, 1)
    );
    // Enforcement is back on after migrating.
    let orphan: Result<(), Error> = database.write(|tx| {
        tx.execute("INSERT INTO child VALUES (99)", [])?;
        Ok(())
    });
    assert!(orphan.is_err());
}

#[test]
fn a_database_newer_than_the_code_is_refused_unchanged() {
    const NEWER: Schema = Schema {
        owner: "notes",
        migrations: &[NOTES.migrations[0], "CREATE TABLE tag (name TEXT) STRICT;"],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let key = DatabaseKey::generate().unwrap();
    drop(Database::create(&path, &key, &[NEWER]).unwrap());
    let before = fs::read(&path).unwrap();

    assert!(matches!(
        Database::open(&path, &key, &[NOTES]),
        Err(Error::NewerSchema {
            found: 2,
            supported: 1,
            ..
        })
    ));
    // A schema this build does not know at all.
    assert!(matches!(
        Database::open(&path, &key, &[]),
        Err(Error::NewerSchema { supported: 0, .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_panicking_write_rolls_back_and_the_writer_survives() {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::create(
        &dir.path().join("a.db"),
        &DatabaseKey::generate().unwrap(),
        &[NOTES],
    )
    .unwrap();
    let outcome: Result<(), Error> = database.write(|tx| {
        tx.execute("INSERT INTO note (body) VALUES ('lost')", [])?;
        panic!("deliberate test panic")
    });
    assert!(matches!(outcome, Err(Error::WritePanicked)));
    insert(&database, "after");
    assert_eq!(count(&database, "note"), 1);
}

#[test]
fn concurrent_writers_and_readers_all_complete() {
    let dir = tempfile::tempdir().unwrap();
    let database = Arc::new(
        Database::create(
            &dir.path().join("a.db"),
            &DatabaseKey::generate().unwrap(),
            &[NOTES],
        )
        .unwrap(),
    );
    // More threads than the write queue holds.
    let threads: Vec<_> = (0..96)
        .map(|_| {
            let database = Arc::clone(&database);
            thread::spawn(move || {
                insert(&database, "x");
                count(&database, "note")
            })
        })
        .collect();
    for thread in threads {
        assert!(thread.join().unwrap() > 0);
    }
    assert_eq!(count(&database, "note"), 96);
}

/// Records how FTS5 `unicode61` treats Turkish. See ADR-0004.
#[test]
fn fts5_searches_turkish_text_but_does_not_apply_turkish_casing() {
    const SEARCH: Schema = Schema {
        owner: "search",
        migrations: &["CREATE VIRTUAL TABLE doc USING fts5(body);"],
    };
    let dir = tempfile::tempdir().unwrap();
    let database = Database::create(
        &dir.path().join("a.db"),
        &DatabaseKey::generate().unwrap(),
        &[SEARCH],
    )
    .unwrap();
    database
        .write(|tx| {
            for body in ["İstanbul'da şık çiçekçi", "ışık ve gölge", "ISPARTA gülü"] {
                tx.execute("INSERT INTO doc (body) VALUES (?1)", [body])?;
            }
            Ok::<_, Error>(())
        })
        .unwrap();
    let matches = |query: &'static str| -> bool {
        database
            .read(|connection| {
                Ok::<_, Error>(
                    connection
                        .prepare("SELECT 1 FROM doc WHERE doc MATCH ?1")?
                        .exists([query])?,
                )
            })
            .unwrap()
    };

    // Case and diacritics are folded.
    for query in [
        "istanbul",
        "İSTANBUL",
        "ÇİÇEKÇİ",
        "cicekci",
        "GÖLGE",
        "golge",
        "ışık",
    ] {
        assert!(matches(query), "{query} should match");
    }
    // Dotless ı is a separate letter, but I folds to i and not to ı.
    assert!(!matches("IŞIK"));
    assert!(!matches("isik"));
    assert!(matches("isparta"));
    assert!(!matches("ısparta"));
}
