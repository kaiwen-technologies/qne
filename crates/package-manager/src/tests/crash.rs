//! Kills a real child process at every step of every operation, recovers in
//! the parent and requires the complete old or the complete new state.

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::json;

use super::{
    failpoints::{self, Action, STEPS},
    kit::*,
};
use crate::{Authorized, Limits, PackageStore, StoreError, TrustStore};

const MODULE: &str = "official.alpha";
const VAR: &str = "QNE_CRASH";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    FirstInstall,
    Update,
    Confirm,
    Rollback,
    RollbackFirst,
    Uninstall,
    DeleteData,
    Recover,
}

const OPS: [Op; 8] = [
    Op::FirstInstall,
    Op::Update,
    Op::Confirm,
    Op::Rollback,
    Op::RollbackFirst,
    Op::Uninstall,
    Op::DeleteData,
    Op::Recover,
];

fn spec(version: &str, schema: u32) -> Spec {
    Spec::new(MODULE, version).with("dataSchemaVersion", json!(schema))
}

fn store(dir: &Path) -> PackageStore {
    PackageStore::open(&dir.join("store"), Limits::default()).unwrap()
}

/// What the parent leaves on disk for the child to install.
struct Inputs {
    release: Authorized,
    trust: TrustStore,
    bytes: Vec<u8>,
}

fn inputs(dir: &Path, version: &str) -> Inputs {
    let trust = TrustStore::open(
        &dir.join(format!("trust-{version}")),
        &fs::read(dir.join("root.json")).unwrap(),
    )
    .unwrap();
    let id = id(MODULE);
    Inputs {
        release: trust
            .authorize(&id, &version.parse().unwrap(), &environment(), now())
            .unwrap(),
        trust,
        bytes: fs::read(dir.join(format!("{version}.wmod"))).unwrap(),
    }
}

fn install(store: &mut PackageStore, dir: &Path, version: &str) -> Result<(), StoreError> {
    let inputs = inputs(dir, version);
    store
        .install(
            &inputs.release,
            &inputs.trust,
            &inputs.bytes[..],
            now(),
            &mut Data,
        )
        .map(drop)
}

fn run(op: Op, dir: &Path) -> Result<(), StoreError> {
    let mut store = store(dir);
    let id = id(MODULE);
    match op {
        Op::FirstInstall => install(&mut store, dir, "1.0.0"),
        Op::Update => install(&mut store, dir, "2.0.0"),
        Op::Confirm => store.confirm(&id, &mut Data),
        Op::Rollback | Op::RollbackFirst => {
            let trust = inputs(dir, "1.0.0").trust;
            store.rollback(&id, &trust, &mut Data)
        }
        Op::Uninstall => store.uninstall(&id, &mut Data),
        Op::DeleteData => store.delete_data(&id, &mut Data),
        Op::Recover => {
            assert!(store.recover(&mut Data)?.is_empty());
            Ok(())
        }
    }
}

/// A fresh directory in the state `op` starts from.
fn prepare(op: Op) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let registry = Registry::new();
    fs::write(path.join("root.json"), registry.root()).unwrap();
    for (version, schema) in [("1.0.0", 1), ("2.0.0", 2)] {
        let package = spec(version, schema).package();
        fs::write(path.join(format!("{version}.wmod")), &package.bytes).unwrap();
        drop(registry.trust(&path.join(format!("trust-{version}")), 1, &[&package]));
    }
    let mut store = store(path);
    let id = id(MODULE);
    if op != Op::FirstInstall {
        install(&mut store, path, "1.0.0").unwrap();
    }
    if !matches!(op, Op::FirstInstall | Op::RollbackFirst) {
        store.confirm(&id, &mut Data).unwrap();
    }
    if matches!(op, Op::Confirm | Op::Rollback | Op::Recover) {
        install(&mut store, path, "2.0.0").unwrap();
    }
    if op == Op::Recover {
        store.confirm(&id, &mut Data).unwrap();
    }
    if op == Op::DeleteData {
        store.uninstall(&id, &mut Data).unwrap();
    }
    dir
}

fn copy(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir(&target).unwrap();
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Building a starting state is much slower than copying it.
fn duplicate(template: &tempfile::TempDir) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy(template.path(), dir.path());
    dir
}

/// Everything a user can observe. Also checks that nothing is left half done.
fn observe(dir: &Path) -> String {
    let store = store(dir);
    let id = id(MODULE);
    let module: PathBuf = dir.join("store/modules").join(MODULE);
    let active = store.active(&id).unwrap();
    assert!(!module.join("staging").exists(), "staging left behind");
    let versions: BTreeSet<PathBuf> = fs::read_dir(module.join("versions"))
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    let mut referenced = BTreeSet::new();
    let mut out = String::new();
    if let Some(active) = &active {
        for installed in std::iter::once(&active.current).chain(&active.previous) {
            let package = store.package_dir(&id, installed);
            let manifest = fs::read_to_string(package.join("manifest.json")).unwrap();
            assert!(manifest.contains(&format!("\"{}\"", installed.version)));
            let page = fs::read_to_string(package.join("ui/index.html")).unwrap();
            assert!(page.ends_with(&format!("{} {}</p>", MODULE, installed.version)));
            referenced.insert(package);
        }
        let previous = active.previous.as_ref().map(|p| p.version.to_string());
        out = format!(
            "{} confirmed={} previous={previous:?}",
            active.current.version, active.confirmed
        );
    }
    assert_eq!(versions, referenced, "version folders do not match");
    let data = store.data_dir(&id);
    format!(
        "{out} | data={:?} state={:?} snapshot={:?}",
        data.exists(),
        fs::read_to_string(data.join(STATE)).ok(),
        fs::read_to_string(data.join(SNAPSHOT)).ok(),
    )
}

/// The child's side. Does nothing in a normal test run.
#[test]
fn child() {
    let Ok(request) = env::var(VAR) else {
        return;
    };
    let mut parts = request.splitn(4, '|');
    let mut next = || parts.next().unwrap();
    let op = OPS[next().parse::<usize>().unwrap()];
    let step = next();
    let nth = next().parse().unwrap();
    let dir = PathBuf::from(next());
    failpoints::arm(step, nth, Action::Abort);
    run(op, &dir).unwrap();
}

/// Runs `op` in a child that dies at the `nth` visit of `step`. False if the
/// child finished without getting there.
fn crash(op: Op, step: &str, nth: usize, dir: &Path) -> bool {
    let index = OPS.iter().position(|o| *o == op).unwrap();
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::crash::child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(VAR, format!("{index}|{step}|{nth}|{}", dir.display()))
        .output()
        .unwrap();
    if output.status.success() {
        return false;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    // An abort, not a failing assertion in the child.
    assert!(!stderr.contains("panicked"), "{op:?} {step}: {stderr}");
    true
}

fn recover(dir: &Path) {
    let failed = store(dir).recover(&mut Data).unwrap();
    assert!(failed.is_empty(), "{failed:?}");
}

/// Crashes `op` everywhere it can and returns the steps that were reached.
/// `committed(step, nth)` says whether the new state must be the result.
fn every_crash(op: Op, committed: impl Fn(&str, usize) -> bool) -> BTreeSet<&'static str> {
    let template = prepare(op);
    let (old, new) = {
        let dir = duplicate(&template);
        let old = observe(dir.path());
        run(op, dir.path()).unwrap();
        (old, observe(dir.path()))
    };
    assert_ne!(old, new);
    let mut reached = BTreeSet::new();
    for step in STEPS {
        for nth in 1.. {
            let dir = duplicate(&template);
            if !crash(op, step, nth, dir.path()) {
                break;
            }
            reached.insert(*step);
            recover(dir.path());
            let expected = if committed(step, nth) { &new } else { &old };
            assert_eq!(&observe(dir.path()), expected, "{op:?} {step} #{nth}");
            recover(dir.path());
            assert_eq!(&observe(dir.path()), expected, "recovery is not idempotent");
        }
    }
    reached
}

const INSTALL_STEPS: [&str; 10] = [
    "write.before-rename",
    "install.staging",
    "install.copied",
    "install.extracting",
    "install.verified",
    "install.moved",
    "hook.mid-migrate",
    "install.migrated",
    "install.activated",
    "install.cleaned",
];

fn install_committed(step: &str, _: usize) -> bool {
    matches!(step, "install.activated" | "install.cleaned")
}

/// Everything after the journal is on disk rolls forward.
fn journalled(step: &str, nth: usize) -> bool {
    !(step == "write.before-rename" && nth == 1)
}

#[test]
fn first_install() {
    let reached = every_crash(Op::FirstInstall, install_committed);
    assert_eq!(reached, BTreeSet::from(INSTALL_STEPS));
}

#[test]
fn update_with_migration() {
    let reached = every_crash(Op::Update, install_committed);
    assert_eq!(reached, BTreeSet::from(INSTALL_STEPS));
}

#[test]
fn confirm() {
    let reached = every_crash(Op::Confirm, journalled);
    let expected = [
        "write.before-rename",
        "confirm.journal",
        "confirm.marked",
        "confirm.discarded",
    ];
    assert_eq!(reached, BTreeSet::from(expected));
}

const ROLLBACK_STEPS: [&str; 5] = [
    "write.before-rename",
    "rollback.journal",
    "rollback.restored",
    "rollback.activated",
    "rollback.discarded",
];

#[test]
fn rollback_of_an_update() {
    let reached = every_crash(Op::Rollback, journalled);
    assert_eq!(reached, BTreeSet::from(ROLLBACK_STEPS));
}

#[test]
fn rollback_of_a_first_install() {
    let reached = every_crash(Op::RollbackFirst, journalled);
    assert_eq!(reached, BTreeSet::from(ROLLBACK_STEPS));
}

#[test]
fn uninstall() {
    let reached = every_crash(Op::Uninstall, journalled);
    let expected = [
        "write.before-rename",
        "uninstall.journal",
        "uninstall.retained",
        "uninstall.deactivated",
    ];
    assert_eq!(reached, BTreeSet::from(expected));
}

#[test]
fn delete_data() {
    let reached = every_crash(Op::DeleteData, journalled);
    let expected = ["write.before-rename", "delete.journal", "delete.data"];
    assert_eq!(reached, BTreeSet::from(expected));
}

/// A second crash while undoing a half-finished update.
#[test]
fn crash_during_recovery() {
    let template = prepare(Op::Update);
    let interrupted = || {
        let dir = duplicate(&template);
        assert!(crash(Op::Update, "install.migrated", 1, dir.path()));
        dir
    };
    let old = observe(duplicate(&template).path());
    for step in ["abort.restored", "abort.discarded"] {
        let dir = interrupted();
        assert!(crash(Op::Recover, step, 1, dir.path()), "{step}");
        recover(dir.path());
        assert_eq!(observe(dir.path()), old, "{step}");
    }
}
