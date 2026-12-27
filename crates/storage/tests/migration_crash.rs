//! Kills a process while it migrates a profile. The process is this test binary, re-executed to
//! run `migrating`.
//!
//! This shows atomicity across a process kill. It says nothing about power loss.
#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use qne_storage::{Error, Profile, Schema};

const ROWS: i64 = 20_000;
const FIRST: &str = "CREATE TABLE note (id INTEGER PRIMARY KEY, body TEXT NOT NULL) STRICT;";
const OLD: Schema = Schema {
    owner: "notes",
    migrations: &[FIRST],
};
/// Rebuilds a table and changes every row twice, in two migrations. More than the page cache
/// holds, so that parts are in the log long before the commit.
const NEW: Schema = Schema {
    owner: "notes",
    migrations: &[
        FIRST,
        "CREATE TABLE note_new (id INTEGER PRIMARY KEY, body TEXT NOT NULL, seen INTEGER NOT NULL)
             STRICT;
         INSERT INTO note_new SELECT id, body || '!', 0 FROM note;
         DROP TABLE note;
         ALTER TABLE note_new RENAME TO note;",
        "UPDATE note SET seen = seen + 1;",
    ],
};
/// How much more the log has at each next kill.
const STEP: u64 = 512 << 10;
const PROFILE_ENV: &str = "QNE_TEST_MIGRATE_PROFILE";

/// Only does something when spawned by the test below.
#[test]
#[ignore = "helper process for the crash test"]
fn migrating() {
    if let Some(dir) = env::var_os(PROFILE_ENV) {
        Profile::open(Path::new(&dir), &[NEW]).unwrap();
    }
}

fn log_of(dir: &Path) -> Option<PathBuf> {
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.file_name().to_string_lossy().ends_with("-wal") {
                return Some(entry.path());
            }
        }
    }
    None
}

/// Migrates in a process that is killed once its log has `bytes`, or has ended before that.
/// Returns whether it was killed.
fn kill_at(dir: &Path, bytes: u64) -> bool {
    let mut child = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "migrating"])
        .env(PROFILE_ENV, dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let killed = loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "the migration itself failed");
            break false;
        }
        // The size in the folder is stale while the file is open, the one of the file is not.
        let size = log_of(dir).and_then(|log| fs::File::open(log).ok()?.metadata().ok());
        if size.is_some_and(|log| log.len() >= bytes) {
            child.kill().unwrap();
            break true;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "too slow");
        thread::sleep(Duration::from_millis(1));
    };
    child.wait().unwrap();
    killed
}

fn rows(profile: &Profile, condition: &'static str) -> i64 {
    let sql = format!("SELECT count(*) FROM note WHERE {condition}");
    (profile.database())
        .read(move |c| Ok::<_, Error>(c.query_row(&sql, [], |row| row.get(0))?))
        .unwrap()
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn a_migration_that_is_killed_happens_completely_or_not_at_all() {
    let parent = tempfile::tempdir().unwrap();
    let old = parent.path().join("old");
    let profile = Profile::create(&old, "correct horse battery", &[OLD]).unwrap();
    (profile.database())
        .write(|tx| {
            tx.execute(
                "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                 INSERT INTO note SELECT i, printf('%0200d', i) FROM n",
                [ROWS],
            )?;
            Ok::<_, Error>(())
        })
        .unwrap();
    drop(profile);

    let mut in_the_middle = 0;
    // From before the first change to after the last one.
    for step in 0.. {
        let bytes = step * STEP;
        let dir = parent.path().join(step.to_string());
        copy(&old, &dir);
        let killed = kill_at(&dir, bytes);
        match Profile::open(&dir, &[OLD]) {
            Ok(profile) => {
                assert!(killed);
                in_the_middle += u32::from(bytes > 0);
                assert_eq!(
                    rows(&profile, "body = printf('%0200d', id)"),
                    ROWS,
                    "{bytes}"
                );
                let columns = "(SELECT count(*) FROM pragma_table_info('note')) = 2";
                assert_eq!(rows(&profile, columns), ROWS, "{bytes}");
            }
            Err(Error::NewerSchema { .. }) => {}
            Err(error) => panic!("{bytes}: {error}"),
        }
        // Whatever was the case, the next start finishes it, and nothing happens twice.
        let profile = Profile::open(&dir, &[NEW]).unwrap();
        let migrated = "body = printf('%0200d', id) || '!' AND seen = 1";
        assert_eq!(rows(&profile, migrated), ROWS, "{bytes}");
        if !killed {
            break;
        }
    }
    assert!(
        in_the_middle >= 5,
        "only {in_the_middle} kills fell into the migration"
    );
}
