#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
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

#[test]
fn a_damaged_envelope_is_reported_blocks_backup_and_can_be_repaired() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    book(&profile);
    assert!(profile.recovery_intact().unwrap());
    let envelope = live_generation(&dir).join("key.recovery");
    let original = fs::read(&envelope).unwrap();
    drop(profile);

    for damaged in [Some(&b""[..]), Some(&original[..original.len() - 1]), None] {
        match damaged {
            Some(bytes) => fs::write(&envelope, bytes).unwrap(),
            None => fs::remove_file(&envelope).unwrap(),
        }
        // The DPAPI key still works, so the user is not locked out.
        let profile = Profile::open(&dir, &[SCHEMA]).unwrap();
        assert!(!profile.recovery_intact().unwrap());
        let backup = root.path().join("refused");
        assert!(matches!(
            profile.backup(&backup),
            Err(Error::RecoveryDamaged)
        ));
        assert!(!backup.exists());

        profile.repair_recovery().unwrap();
        assert!(profile.recovery_intact().unwrap());
        assert_eq!(fs::read(&envelope).unwrap(), original);
    }
    let backup = root.path().join("backup");
    Profile::open(&dir, &[SCHEMA])
        .unwrap()
        .backup(&backup)
        .unwrap();
    Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA])
        .unwrap()
        .activate()
        .unwrap();
    assert!(
        Profile::open(&dir, &[SCHEMA])
            .unwrap()
            .recovery_intact()
            .unwrap()
    );
}

#[test]
fn create_refuses_a_directory_whose_pointer_was_lost() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    book(&Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap());
    let pointer = fs::read(dir.join("CURRENT")).unwrap();
    fs::remove_file(dir.join("CURRENT")).unwrap();

    assert!(matches!(
        Profile::create(&dir, PASSPHRASE, &[SCHEMA]),
        Err(Error::OrphanedData)
    ));
    assert!(!dir.join("CURRENT").exists());
    fs::write(dir.join("CURRENT"), pointer).unwrap();
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (1, 1));
}

#[test]
fn a_failed_create_leaves_nothing_that_blocks_the_next() {
    const BROKEN: Schema = Schema {
        owner: "ledger",
        migrations: &["NOT SQL"],
    };
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    assert!(Profile::create(&dir, PASSPHRASE, &[BROKEN]).is_err());
    Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
}

#[test]
fn restore_refuses_a_copy_whose_data_is_still_in_the_log() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    book(&profile);
    // The files of a running profile, copied by hand.
    let copy = root.path().join("copy");
    fs::create_dir(&copy).unwrap();
    for file in ["qne.db", "qne.db-wal", "key.recovery"] {
        fs::copy(live_generation(&dir).join(file), copy.join(file)).unwrap();
    }
    let target = root.path().join("target");
    assert!(matches!(
        Profile::stage_restore(&target, &copy, PASSPHRASE, &[SCHEMA]),
        Err(Error::SourceNotSelfContained)
    ));
}

#[test]
fn restore_refuses_a_backup_from_a_newer_build() {
    const NEWER: Schema = Schema {
        owner: "ledger",
        migrations: &[
            SCHEMA.migrations[0],
            "CREATE TABLE audit (note TEXT) STRICT;",
        ],
    };
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let backup = root.path().join("backup");
    Profile::create(&dir, PASSPHRASE, &[NEWER])
        .unwrap()
        .backup(&backup)
        .unwrap();
    assert!(matches!(
        Profile::stage_restore(&root.path().join("older"), &backup, PASSPHRASE, &[SCHEMA]),
        Err(Error::NewerSchema { .. })
    ));
}

#[test]
fn an_activation_that_fails_does_not_take_effect_later() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let backup = root.path().join("backup");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    profile.backup(&backup).unwrap();
    book(&profile);
    drop(profile);

    let staged = Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA]).unwrap();
    let staging = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("new-")
        })
        .unwrap();
    // Windows does not rename a directory while a file in it is open.
    let open = fs::File::open(staging.join("qne.db")).unwrap();
    assert!(staged.activate().is_err());
    drop(open);
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (1, 1));
}

#[test]
fn a_damaged_pointer_is_typed_never_followed_and_can_be_restored_over() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let backup = root.path().join("backup");
    book(&Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap());
    Profile::open(&dir, &[SCHEMA])
        .unwrap()
        .backup(&backup)
        .unwrap();
    // A working generation outside the profile directory, which must not be reachable.
    let outside = root.path().join("outside");
    drop(Profile::create(&outside, PASSPHRASE, &[SCHEMA]).unwrap());
    let escape = format!(
        "../outside/{}",
        live_generation(&outside)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
    );

    for damaged in [
        escape.as_bytes(),
        b"",
        b"gen-",
        b"gen-0123456789abcdeF",
        b"gen-0123456789abcdef\n",
        b"\xff\xfe not UTF-8",
    ] {
        fs::write(dir.join("CURRENT"), damaged).unwrap();
        for outcome in [
            Profile::open(&dir, &[SCHEMA]),
            Profile::recover(&dir, PASSPHRASE, &[SCHEMA]),
        ] {
            assert!(matches!(outcome, Err(Error::DamagedPointer)), "{damaged:?}");
        }
    }

    Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA])
        .unwrap()
        .activate()
        .unwrap();
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (1, 1));
}

#[test]
fn only_leftovers_are_removed_and_a_leftover_in_use_does_not_stop_opening() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    drop(Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap());
    let live = live_generation(&dir);
    let leftover = dir.join("new-0123456789abcdef");
    let superseded = dir.join("gen-0123456789abcdef");
    let unrelated = dir.join("new-folder");
    for path in [&leftover, &superseded, &unrelated] {
        fs::create_dir(path).unwrap();
        fs::write(path.join("qne.db"), "x").unwrap();
    }

    // Nothing is removed when the profile does not open.
    fs::write(dir.join("CURRENT"), "damaged").unwrap();
    assert!(Profile::open(&dir, &[SCHEMA]).is_err());
    assert!(leftover.exists());
    fs::write(
        dir.join("CURRENT"),
        live.file_name().unwrap().to_str().unwrap(),
    )
    .unwrap();

    // The pointer is fine but the live generation cannot be opened.
    let os_key = live.join("key.dpapi");
    let protected = fs::read(&os_key).unwrap();
    flip_byte(&os_key, 40);
    assert!(Profile::open(&dir, &[SCHEMA]).is_err());
    assert!(leftover.exists());
    fs::write(&os_key, protected).unwrap();

    // Opened without sharing, so it cannot be deleted.
    let held = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(leftover.join("qne.db"))
        .unwrap();
    drop(Profile::open(&dir, &[SCHEMA]).unwrap());
    assert!(leftover.join("qne.db").exists());
    drop(held);
    drop(Profile::open(&dir, &[SCHEMA]).unwrap());
    assert!(!leftover.exists());
    assert!(superseded.exists() && unrelated.exists() && live.exists());
}

#[test]
fn a_change_for_the_backup_reaches_only_the_copy_and_a_failed_one_leaves_nothing() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    let table = "CREATE TABLE only_in_backup (x INTEGER) STRICT";
    let exists = "SELECT count(*) FROM sqlite_schema WHERE name = 'only_in_backup'";
    let backup = root.path().join("backup");

    let failed = profile.backup_with(&backup, |tx| {
        tx.execute_batch(table)?;
        Err(Error::NotFound)
    });
    assert!(matches!(failed, Err(Error::NotFound)));
    assert!(!backup.exists());

    profile
        .backup_with(&backup, |tx| Ok::<_, Error>(tx.execute_batch(table)?))
        .unwrap();
    assert!(qne_storage::is_backup(&backup));
    assert_eq!(
        fs::read_dir(&backup).unwrap().count(),
        2,
        "no log beside it"
    );
    let count = |c: &rusqlite::Connection| Ok::<i64, Error>(c.query_row(exists, [], |r| r.get(0))?);
    assert_eq!(profile.database().read(count).unwrap(), 0);
    drop(profile);
    let staged = Profile::stage_restore(&dir, &backup, PASSPHRASE, &[SCHEMA]).unwrap();
    assert_eq!(staged.read(count).unwrap(), 1);
}

#[test]
fn only_the_new_passphrase_opens_after_a_change_and_old_backups_keep_theirs() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    book(&profile);
    let (old, new) = (root.path().join("old"), root.path().join("new"));
    profile.backup(&old).unwrap();
    let file = live_generation(&dir).join("key.recovery");
    let before = fs::read(&file).unwrap();

    assert!(matches!(
        profile.change_passphrase("something else", "changed"),
        Err(Error::RecoveryFailed)
    ));
    assert!(matches!(
        profile.change_passphrase(PASSPHRASE, ""),
        Err(Error::EmptyPassphrase)
    ));
    // The file cannot be replaced, so the copy in the database goes back as well.
    let blocker = live_generation(&dir).join("key.recovery.new");
    fs::create_dir(&blocker).unwrap();
    assert!(profile.change_passphrase(PASSPHRASE, "changed").is_err());
    fs::remove_dir(&blocker).unwrap();
    assert_eq!(fs::read(&file).unwrap(), before);
    assert!(profile.recovery_intact().unwrap());

    profile.change_passphrase(PASSPHRASE, "changed").unwrap();
    assert!(profile.recovery_intact().unwrap());
    profile.backup(&new).unwrap();
    drop(profile);
    fs::remove_file(live_generation(&dir).join("key.dpapi")).unwrap();
    assert!(matches!(
        Profile::recover(&dir, PASSPHRASE, &[SCHEMA]),
        Err(Error::RecoveryFailed)
    ));
    let profile = Profile::recover(&dir, "changed", &[SCHEMA]).unwrap();
    assert_eq!(totals(&profile), (1, 1));
    drop(profile);
    for (backup, right, wrong) in [(&old, PASSPHRASE, "changed"), (&new, "changed", PASSPHRASE)] {
        let stage = |passphrase| Profile::stage_restore(&dir, backup, passphrase, &[SCHEMA]);
        assert!(matches!(stage(wrong), Err(Error::RecoveryFailed)));
        stage(right).unwrap();
    }
}

#[test]
fn before_a_newer_schema_the_profile_is_copied_as_it_was() {
    const NEWER: Schema = Schema {
        owner: "ledger",
        migrations: &[
            SCHEMA.migrations[0],
            "DELETE FROM debit; ALTER TABLE debit ADD COLUMN paid INTEGER;",
        ],
    };
    const BROKEN: Schema = Schema {
        owner: "ledger",
        migrations: &[SCHEMA.migrations[0], "DELETE FROM missing;"],
    };
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let copy = dir.join("before-update");
    let profile = Profile::create(&dir, PASSPHRASE, &[SCHEMA]).unwrap();
    book(&profile);
    drop(profile);
    drop(Profile::open(&dir, &[SCHEMA]).unwrap());
    assert!(!copy.exists(), "nothing was going to change");

    // Without room for the copy nothing changes. A file where its folder goes does the same.
    fs::write(dir.join("before-update.new"), "").unwrap();
    assert!(Profile::open(&dir, &[NEWER]).is_err());
    fs::remove_file(dir.join("before-update.new")).unwrap();
    assert!(Profile::open(&dir, &[BROKEN]).is_err());
    assert_eq!(totals(&Profile::open(&dir, &[SCHEMA]).unwrap()), (1, 1));

    let profile = Profile::open(&dir, &[NEWER]).unwrap();
    assert_eq!(totals(&profile), (0, 1));
    drop(profile);
    assert!(!dir.join("before-update.new").exists());
    // An older Qne can no longer read the profile, but it can read the copy, with either key.
    assert!(matches!(
        Profile::open(&dir, &[SCHEMA]),
        Err(Error::NewerSchema { .. })
    ));
    for lost in [None, Some("key.dpapi")] {
        let old = root.path().join(format!("old-{}", lost.is_some()));
        let generation = old.join("gen-0123456789abcdef");
        fs::create_dir_all(&generation).unwrap();
        for file in ["qne.db", "key.dpapi", "key.recovery"] {
            if Some(file) != lost {
                fs::copy(copy.join(file), generation.join(file)).unwrap();
            }
        }
        fs::write(old.join("CURRENT"), "gen-0123456789abcdef").unwrap();
        let opened = match lost {
            None => Profile::open(&old, &[SCHEMA]),
            Some(_) => Profile::recover(&old, PASSPHRASE, &[SCHEMA]),
        };
        assert_eq!(totals(&opened.unwrap()), (1, 1));
    }
    let profile = Profile::open(&dir, &[NEWER]).unwrap();
    assert!(copy.exists(), "opening again changes nothing");
    let other = "another passphrase for this";
    assert!(profile.change_passphrase("wrong", other).is_err());
    assert!(copy.exists());
    profile.change_passphrase(PASSPHRASE, other).unwrap();
    assert!(!copy.exists(), "it opened with the old passphrase");
}
