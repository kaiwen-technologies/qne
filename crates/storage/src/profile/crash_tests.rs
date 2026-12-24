//! Kills a real process at each step of creation and restore. The worker is this test binary,
//! re-executed to run `worker`, which parks at the named step until the parent kills it.
#![allow(clippy::unwrap_used)]

use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    thread,
};

use crate::{Error, Profile, Schema};

const SCHEMA: &[Schema] = &[Schema {
    owner: "ledger",
    migrations: &["CREATE TABLE entry (id INTEGER PRIMARY KEY) STRICT;"],
}];
const PASSPHRASE: &str = "test";
const DIR_ENV: &str = "QNE_TEST_PROFILE_DIR";
const STEP_ENV: &str = "QNE_TEST_STOP_AT";
const READY: &str = "worker-ready";

pub(super) fn reach(step: &str) {
    if env::var(STEP_ENV).is_ok_and(|stop_at| stop_at == step) {
        println!("{READY}");
        std::io::stdout().flush().unwrap();
        loop {
            thread::park();
        }
    }
}

/// Restores if there is a backup beside the profile, and otherwise creates the profile.
#[test]
#[ignore = "helper process for the crash tests"]
fn worker() {
    let Ok(root) = env::var(DIR_ENV) else {
        return;
    };
    let (dir, backup) = (
        Path::new(&root).join("profile"),
        Path::new(&root).join("backup"),
    );
    if backup.exists() {
        Profile::stage_restore(&dir, &backup, PASSPHRASE, SCHEMA)
            .unwrap()
            .activate()
            .unwrap();
    } else {
        Profile::create(&dir, PASSPHRASE, SCHEMA).unwrap();
    }
}

fn kill_at(root: &Path, step: &str) {
    let mut child = Command::new(env::current_exe().unwrap())
        .args([
            "profile::crash_tests::worker",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env(DIR_ENV, root)
        .env(STEP_ENV, step)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // The harness prints on the same line, so match the suffix. EOF means the worker ended.
    let reached = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .any(|line| line.unwrap().ends_with(READY));
    assert!(reached, "the worker never reached {step}");
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
}

fn add_entry(profile: &Profile) {
    profile
        .database()
        .write(|tx| {
            tx.execute("INSERT INTO entry DEFAULT VALUES", [])?;
            Ok::<_, Error>(())
        })
        .unwrap();
}

fn entries(profile: &Profile) -> i64 {
    profile
        .database()
        .read(|connection| {
            Ok::<_, Error>(
                connection.query_row("SELECT count(*) FROM entry", [], |row| row.get(0))?,
            )
        })
        .unwrap()
}

#[test]
fn a_killed_creation_can_always_be_opened_or_repeated() {
    // The step, and whether the profile had been published by then.
    for (step, published) in [
        ("staging-created", false),
        ("keys-written", false),
        ("database-built", false),
        ("pointer-temporary", false),
        ("pointer-written", true),
        ("renamed", true),
    ] {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        kill_at(root.path(), step);

        let profile = if published {
            assert!(
                matches!(
                    Profile::create(&dir, PASSPHRASE, SCHEMA),
                    Err(Error::AlreadyExists)
                ),
                "{step}"
            );
            Profile::open(&dir, SCHEMA)
        } else {
            assert!(
                matches!(Profile::open(&dir, SCHEMA), Err(Error::NotFound)),
                "{step}"
            );
            Profile::create(&dir, PASSPHRASE, SCHEMA)
        };
        add_entry(&profile.unwrap());
        assert_eq!(entries(&Profile::open(&dir, SCHEMA).unwrap()), 1, "{step}");
    }
}

#[test]
fn a_killed_restore_leaves_either_the_old_data_or_the_restored_data() {
    for (step, published) in [
        ("staging-created", false),
        ("copied", false),
        ("verified", false),
        ("pointer-temporary", false),
        ("pointer-written", true),
        ("renamed", true),
    ] {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let profile = Profile::create(&dir, PASSPHRASE, SCHEMA).unwrap();
        add_entry(&profile);
        profile.backup(&root.path().join("backup")).unwrap();
        add_entry(&profile);
        drop(profile);
        let original = dir.join(fs::read_to_string(dir.join("CURRENT")).unwrap());

        kill_at(root.path(), step);

        let expected = if published { 1 } else { 2 };
        assert_eq!(
            entries(&Profile::open(&dir, SCHEMA).unwrap()),
            expected,
            "{step}"
        );
        assert!(original.join("qne.db").exists(), "{step}");
    }
}
