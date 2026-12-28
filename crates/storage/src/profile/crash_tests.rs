//! Kills a real process at each step of creation, restore and cleanup, and injects faults with
//! real file handles. The worker is this test binary, re-executed to run `worker`, which parks
//! at the named step until the parent kills it.
#![allow(clippy::unwrap_used)]

use std::{
    cell::RefCell,
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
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

type Action = (&'static str, Box<dyn FnOnce()>);

thread_local! {
    static ACTIONS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

/// Runs `action` the next time this thread reaches `step`.
fn at(step: &'static str, action: impl FnOnce() + 'static) {
    ACTIONS.with_borrow_mut(|actions| actions.push((step, Box::new(action))));
}

pub(super) fn reach(step: &str) {
    let (due, later): (Vec<Action>, Vec<Action>) = ACTIONS
        .take()
        .into_iter()
        .partition(|(wanted, _)| *wanted == step);
    ACTIONS.set(later);
    for (_, action) in due {
        action();
    }
    if env::var(STEP_ENV).is_ok_and(|stop_at| stop_at == step) {
        println!("{READY}");
        std::io::stdout().flush().unwrap();
        loop {
            thread::park();
        }
    }
}

/// Restores if there is a backup beside the profile, changes the passphrase if it is to stop at a
/// step of that, and otherwise opens or creates it.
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
    } else if dir.join("CURRENT").exists() {
        let profile = Profile::open(&dir, SCHEMA).unwrap();
        if env::var(STEP_ENV).is_ok_and(|step| step.starts_with("passphrase-")) {
            profile.change_passphrase(PASSPHRASE, "changed").unwrap();
        }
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
        assert_eq!(unfinished(&dir), Vec::<PathBuf>::new(), "{step}");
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
        assert_eq!(unfinished(&dir), Vec::<PathBuf>::new(), "{step}");
    }
}

fn unfinished(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("new-")
        })
        .collect()
}

/// A profile with one entry backed up and two live, under `root`.
fn profile_with_backup(root: &Path) -> PathBuf {
    let dir = root.join("profile");
    let profile = Profile::create(&dir, PASSPHRASE, SCHEMA).unwrap();
    add_entry(&profile);
    profile.backup(&root.join("backup")).unwrap();
    add_entry(&profile);
    dir
}

#[test]
fn a_kill_during_cleanup_leaves_the_profile_intact_and_the_next_open_finishes() {
    for (step, left) in [("cleanup-next", 2), ("cleanup-removed", 1)] {
        let root = tempfile::tempdir().unwrap();
        let dir = profile_with_backup(root.path());
        // Two full copies, as killed restores leave them.
        kill_at(root.path(), "verified");
        kill_at(root.path(), "verified");
        assert_eq!(unfinished(&dir).len(), 2);
        fs::remove_dir_all(root.path().join("backup")).unwrap();

        kill_at(root.path(), step);
        assert_eq!(unfinished(&dir).len(), left, "{step}");

        assert_eq!(entries(&Profile::open(&dir, SCHEMA).unwrap()), 2, "{step}");
        assert_eq!(unfinished(&dir), Vec::<PathBuf>::new(), "{step}");
    }
}

/// Holds a file of the staged generation open once `CURRENT` has been replaced, which makes
/// Windows refuse to rename the directory.
fn hold_staged_file(dir: &Path) -> Rc<RefCell<Option<fs::File>>> {
    let held = Rc::new(RefCell::new(None));
    let (slot, dir) = (Rc::clone(&held), dir.to_owned());
    at("pointer-written", move || {
        let file = fs::File::open(unfinished(&dir)[0].join("qne.db")).unwrap();
        *slot.borrow_mut() = Some(file);
    });
    held
}

#[test]
fn a_rename_refused_for_the_moment_is_retried() {
    let root = tempfile::tempdir().unwrap();
    let dir = profile_with_backup(root.path());
    let staged =
        Profile::stage_restore(&dir, &root.path().join("backup"), PASSPHRASE, SCHEMA).unwrap();
    let held = hold_staged_file(&dir);
    let refused = Rc::new(RefCell::new(false));
    let (release, seen) = (Rc::clone(&held), Rc::clone(&refused));
    at("rename-refused", move || {
        release.borrow_mut().take();
        *seen.borrow_mut() = true;
    });

    staged.activate().unwrap();
    assert!(*refused.borrow(), "Windows refused the first attempt");
    assert_eq!(entries(&Profile::open(&dir, SCHEMA).unwrap()), 1);
}

#[test]
fn a_restore_that_cannot_be_undone_says_it_is_pending() {
    let root = tempfile::tempdir().unwrap();
    let dir = profile_with_backup(root.path());
    let staged =
        Profile::stage_restore(&dir, &root.path().join("backup"), PASSPHRASE, SCHEMA).unwrap();
    let held = hold_staged_file(&dir);
    // A directory where the pointer is written first, so that it cannot be written back.
    let blocker = dir.join("CURRENT.new");
    let in_the_way = blocker.clone();
    at("pointer-written", move || {
        fs::create_dir(in_the_way).unwrap();
    });

    assert!(matches!(staged.activate(), Err(Error::PublicationPending)));
    held.borrow_mut().take();
    fs::remove_dir(blocker).unwrap();
    assert_eq!(entries(&Profile::open(&dir, SCHEMA).unwrap()), 1);
}

fn lose_windows_key(dir: &Path) {
    let live = dir.join(fs::read_to_string(dir.join("CURRENT")).unwrap());
    fs::remove_file(live.join("key.dpapi")).unwrap();
}

#[test]
fn a_killed_passphrase_change_always_leaves_one_that_opens() {
    for step in ["passphrase-recorded", "passphrase-temporary"] {
        // Windows' key survives, or is lost at the same time.
        for lost in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().join("profile");
            drop(Profile::create(&dir, PASSPHRASE, SCHEMA).unwrap());
            kill_at(root.path(), step);

            // Without Windows the user can only have typed the old one, which goes on to count.
            let (right, wrong) = if lost {
                lose_windows_key(&dir);
                let profile = Profile::recover(&dir, PASSPHRASE, SCHEMA).unwrap();
                assert!(profile.recovery_intact().unwrap(), "{step}");
                (PASSPHRASE, "changed")
            } else {
                let profile = Profile::open(&dir, SCHEMA).unwrap();
                assert!(!profile.recovery_intact().unwrap(), "{step}");
                profile.repair_recovery().unwrap();
                ("changed", PASSPHRASE)
            };
            lose_windows_key(&dir);
            assert!(matches!(
                Profile::recover(&dir, wrong, SCHEMA),
                Err(Error::RecoveryFailed)
            ));
            Profile::recover(&dir, right, SCHEMA).unwrap();
        }
    }
}
