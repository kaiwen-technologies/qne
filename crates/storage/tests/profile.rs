#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use qne_storage::{Error, Profile, Schema};

const SCHEMA: Schema = Schema {
    owner: "ledger",
    migrations: &[
        "CREATE TABLE debit (id INTEGER PRIMARY KEY, note TEXT) STRICT;
         CREATE TABLE credit (id INTEGER PRIMARY KEY, note TEXT) STRICT;",
    ],
};
const PASSPHRASE: &str = "correct horse battery staple";

/// One row in each table, in one transaction.
fn book(profile: &Profile) {
    profile
        .database()
        .write(|tx| {
            let note = "x".repeat(500);
            tx.execute("INSERT INTO debit (note) VALUES (?1)", [&note])?;
            tx.execute("INSERT INTO credit (note) VALUES (?1)", [&note])?;
            Ok::<_, Error>(())
        })
        .unwrap();
}

fn totals(profile: &Profile) -> (i64, i64) {
    profile
        .database()
        .read(|connection| {
            Ok::<_, Error>(connection.query_row(
                "SELECT (SELECT count(*) FROM debit), (SELECT count(*) FROM credit)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap()
}

fn live_generation(dir: &Path) -> PathBuf {
    dir.join(fs::read_to_string(dir.join("CURRENT")).unwrap())
}

fn flip_byte(path: &Path, offset: usize) {
    let mut bytes = fs::read(path).unwrap();
    bytes[offset] ^= 0xff;
    fs::write(path, bytes).unwrap();
}

#[test]
fn reopens_through_dpapi_and_refuses_to_overwrite_or_share() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    assert!(matches!(
        Profile::open(&dir, &[SCHEMA]),
        Err(Error::NotFound)
    ));
    assert!(!dir.exists());

    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    book(&profile);
    assert!(matches!(Profile::open(&dir, &[SCHEMA]), Err(Error::InUse)));
    drop(profile);

    assert!(matches!(
        Profile::create(&dir, PASSPHRASE, &[SCHEMA]),
        Err(Error::AlreadyExists)
    ));
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (1, 1));
}

#[test]
fn recovers_with_the_passphrase_after_the_dpapi_key_is_lost() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    book(&Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap());
    let os_key = live_generation(&dir).join("key.dpapi");

    // A blob DPAPI cannot open, as on another machine or after a Windows password reset.
    flip_byte(&os_key, 40);
    assert!(matches!(
        Profile::open(&dir, &[SCHEMA]),
        Err(Error::OsKeyUnavailable)
    ));
    fs::remove_file(&os_key).unwrap();
    assert!(matches!(
        Profile::open(&dir, &[SCHEMA]),
        Err(Error::OsKeyUnavailable)
    ));
    assert!(matches!(
        Profile::recover(&dir, "wrong passphrase", &[SCHEMA]),
        Err(Error::RecoveryFailed)
    ));
    assert!(!os_key.exists());

    assert_eq!(
        totals(&Profile::recover(&dir, PASSPHRASE, &[SCHEMA]).unwrap()),
        (1, 1)
    );
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (1, 1));
}

#[test]
fn backup_taken_during_writes_is_a_consistent_snapshot_and_restores() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    for _ in 0..200 {
        book(&profile);
    }

    let stop = AtomicBool::new(false);
    let backups: Vec<_> = (0..3)
        .map(|n| root.path().join(format!("backup-{n}")))
        .collect();
    let mut written = 0;
    thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let mut written = 0;
            while !stop.load(Ordering::Relaxed) {
                book(&profile);
                written += 1;
            }
            written
        });
        // Stop the writer before unwrapping, or a failed backup would leave the test hanging.
        let outcomes: Vec<_> = backups
            .iter()
            .map(|backup| profile.backup(backup))
            .collect();
        stop.store(true, Ordering::Relaxed);
        for outcome in outcomes {
            outcome.unwrap();
        }
        written = writer.join().unwrap();
    });
    assert!(profile.backup(&backups[0]).is_err(), "never overwrites");
    let live = totals(&profile);
    assert_eq!(live, (200 + written, 200 + written));
    drop(profile);

    // Disaster recovery: a directory with nothing in it, as on a new machine.
    let replacement = root.path().join("replacement");
    Profile::stage_restore(&replacement, &backups[0], PASSPHRASE, &[SCHEMA])
        .unwrap()
        .activate()
        .unwrap();
    let (debit, credit) = totals(&Profile::open(&replacement, &[SCHEMA]).unwrap());
    assert_eq!(debit, credit);

    for backup in &backups {
        assert!(!backup.join("qne.db-wal").exists());
        Profile::stage_restore(&dir, backup, PASSPHRASE, &[SCHEMA])
            .unwrap()
            .activate()
            .unwrap();
        let (debit, credit) = totals(&Profile::open(&dir, &[SCHEMA]).unwrap());
        assert_eq!(debit, credit);
        assert!((200..=live.0).contains(&debit));
    }
}

#[test]
fn a_damaged_backup_or_wrong_passphrase_leaves_the_original_live() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    for _ in 0..100 {
        book(&profile);
    }
    let backup = root.path().join("backup");
    profile.backup(&backup).unwrap();
    book(&profile);
    assert!(matches!(
        Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA]),
        Err(Error::InUse)
    ));
    drop(profile);

    let live = live_generation(&dir);
    let entries = || fs::read_dir(&dir).unwrap().count();
    let entries_before = entries();
    let original = fs::read(backup.join("qne.db")).unwrap();
    let refused = |passphrase| {
        let outcome = Profile::stage_restore(&dir, &backup, passphrase, &[SCHEMA]);
        assert_eq!(live_generation(&dir), live);
        assert_eq!(entries(), entries_before, "staging is discarded");
        outcome.err().unwrap()
    };

    assert!(matches!(refused("wrong"), Error::RecoveryFailed));
    // One byte in the middle of the file, then the last byte of the last page.
    for offset in [original.len() / 2, original.len() - 1] {
        flip_byte(&backup.join("qne.db"), offset);
        let error = refused(PASSPHRASE);
        assert!(
            matches!(
                error,
                Error::IntegrityCheckFailed | Error::KeyRejected | Error::Sqlite(_)
            ),
            "{error}"
        );
        fs::write(backup.join("qne.db"), &original).unwrap();
    }
    fs::write(backup.join("qne.db"), &original[..original.len() - 4096]).unwrap();
    refused(PASSPHRASE);
    fs::write(backup.join("qne.db"), &original).unwrap();

    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (101, 101));

    // A verified restore changes nothing until it is activated.
    drop(Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA]).unwrap());
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (101, 101));
    Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA])
        .unwrap()
        .activate()
        .unwrap();
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (100, 100));
    assert!(live.join("qne.db").exists(), "the replaced data is kept");
}
