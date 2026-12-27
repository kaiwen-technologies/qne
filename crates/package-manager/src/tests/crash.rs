//! Kills a real child process at every step of every operation, recovers in
//! the parent and requires the complete old or the complete new state.

use std::{
    collections::BTreeSet,
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use qne_core::ModuleId;
use serde_json::json;

use super::{
    failpoints::{self, Action, STEPS},
    kit::*,
};
use crate::{
    Authorized, Limits, Migration, MigrationStep, PackageStore, StoreError, TrustStore, UnknownData,
};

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
    /// A newer release replaces a pending one that has been revoked.
    Supersede,
    /// Install over a module with a damaged record and a pending snapshot.
    Repair,
    UninstallDamaged,
    /// Recovery of a damaged journal.
    Quarantine,
    /// Put a preserved snapshot back.
    Restore,
    /// Install again when the snapshot index and data record are damaged.
    Reinstall,
    /// Give up on a restore, a rollback or an install abort that cannot finish.
    AbandonRestore,
    AbandonRollback,
    AbandonInstall,
    /// A restore that fails before it touches anything.
    UnpreservableRestore,
    /// Delete data with a snapshot the hook cannot discard.
    StuckDelete,
    /// Recovery finishing such a deletion once the hook works again.
    RetryDelete,
    /// Delete data when the index and the data record are damaged.
    DeleteDamaged,
    /// Deletions with a snapshot that the hook holds outside the data folder:
    /// one that works, one that cannot discard, the retry of that one, and
    /// deleting again over a damaged record.
    DeletePrivate,
    KeptPrivate,
    RetryPrivate,
    ResolvePrivate,
}

const OPS: [Op; 25] = [
    Op::FirstInstall,
    Op::Update,
    Op::Confirm,
    Op::Rollback,
    Op::RollbackFirst,
    Op::Uninstall,
    Op::DeleteData,
    Op::Recover,
    Op::Supersede,
    Op::Repair,
    Op::UninstallDamaged,
    Op::Quarantine,
    Op::Restore,
    Op::Reinstall,
    Op::AbandonRestore,
    Op::AbandonRollback,
    Op::AbandonInstall,
    Op::UnpreservableRestore,
    Op::StuckDelete,
    Op::RetryDelete,
    Op::DeleteDamaged,
    Op::DeletePrivate,
    Op::KeptPrivate,
    Op::RetryPrivate,
    Op::ResolvePrivate,
];

const STUCK: Broken = Broken {
    preserve: false,
    migrate: true,
    restore: true,
    discard: false,
    list: false,
};

const UNPRESERVABLE: Broken = Broken {
    preserve: true,
    migrate: false,
    restore: false,
    discard: false,
    list: false,
};

const UNDISCARDABLE: Broken = Broken {
    preserve: false,
    migrate: false,
    restore: false,
    discard: true,
    list: false,
};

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

fn private(dir: &Path, discard: bool, list: bool) -> External {
    External {
        dir: dir.join("external"),
        discard,
        list,
    }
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
        Op::Uninstall | Op::UninstallDamaged => store.uninstall(&id, &mut Data),
        Op::Supersede => install(&mut store, dir, "3.0.0"),
        Op::Repair => install(&mut store, dir, "2.0.0"),
        Op::Quarantine => store.recover(&mut Data).map(drop),
        Op::DeleteData => store.delete_data(&id, &mut Data),
        Op::Restore => store.restore_preserved(&id, 2, &mut Data).map(drop),
        Op::Reinstall => {
            let inputs = inputs(dir, "2.0.0");
            let installed = store.install_with(
                &inputs.release,
                &inputs.trust,
                &inputs.bytes[..],
                now(),
                UnknownData::Adopt,
                &mut Data,
            );
            installed.map(drop)
        }
        Op::AbandonRestore | Op::AbandonRollback | Op::AbandonInstall => {
            store.abandon(&id, &mut Broken { ..STUCK })
        }
        Op::StuckDelete => {
            let result = store.delete_data(&id, &mut Broken { ..UNDISCARDABLE });
            assert!(matches!(result, Err(StoreError::DeletionIncomplete { .. })));
            Ok(())
        }
        Op::RetryDelete => {
            assert!(store.recover(&mut Data)?.failed.is_empty());
            Ok(())
        }
        Op::DeleteDamaged => store.delete_data(&id, &mut Data),
        Op::DeletePrivate | Op::ResolvePrivate => {
            store.delete_data(&id, &mut private(dir, false, false))
        }
        Op::KeptPrivate => {
            let result = store.delete_data(&id, &mut private(dir, true, false));
            assert!(matches!(result, Err(StoreError::DeletionIncomplete { .. })));
            Ok(())
        }
        Op::RetryPrivate => {
            let failed = store.recover(&mut private(dir, false, false))?.failed;
            assert!(failed.is_empty(), "{failed:?}");
            Ok(())
        }
        Op::UnpreservableRestore => {
            let result = store.restore_preserved(&id, 2, &mut Broken { ..UNPRESERVABLE });
            assert!(result.is_err());
            Ok(())
        }
        Op::Recover => {
            let failed = store.recover(&mut Data)?.failed;
            assert!((failed.iter()).all(|(_, e)| matches!(e, StoreError::Corrupted(_))));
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
    // 3.0.0 is offered by a catalog that revokes 2.0.0.
    let package = spec("3.0.0", 3).package();
    fs::write(path.join("3.0.0.wmod"), &package.bytes).unwrap();
    let catalog = catalog_payload(
        1,
        vec![module(MODULE, "qne-official", vec![package.release()])],
        vec![revocation(MODULE, "=2.0.0")],
    );
    TrustStore::open(&path.join("trust-3.0.0"), &registry.root())
        .unwrap()
        .update_catalog(&registry.catalog(&catalog), now())
        .unwrap();
    let mut store = store(path);
    let id = id(MODULE);
    if op != Op::FirstInstall {
        install(&mut store, path, "1.0.0").unwrap();
    }
    if !matches!(op, Op::FirstInstall | Op::RollbackFirst) {
        store.confirm(&id, &mut Data).unwrap();
    }
    if matches!(
        op,
        Op::Confirm
            | Op::Rollback
            | Op::Recover
            | Op::Supersede
            | Op::Repair
            | Op::UninstallDamaged
            | Op::Quarantine
            | Op::Restore
            | Op::Reinstall
            | Op::AbandonRestore
            | Op::AbandonRollback
            | Op::UnpreservableRestore
            | Op::StuckDelete
            | Op::RetryDelete
            | Op::DeleteDamaged
    ) {
        install(&mut store, path, "2.0.0").unwrap();
    }
    if op == Op::Recover {
        store.confirm(&id, &mut Data).unwrap();
    }
    let module_dir = path.join("store/modules").join(MODULE);
    if matches!(op, Op::Repair | Op::UninstallDamaged) {
        fs::write(module_dir.join("active.json"), "damaged").unwrap();
    }
    if op == Op::Quarantine {
        fs::write(module_dir.join("journal.json"), "damaged").unwrap();
    }
    // A cut-off update, then uninstalled: its snapshot is preserved.
    if matches!(
        op,
        Op::Restore
            | Op::Reinstall
            | Op::AbandonRestore
            | Op::UnpreservableRestore
            | Op::StuckDelete
            | Op::RetryDelete
            | Op::DeleteDamaged
    ) {
        fs::write(module_dir.join("journal.json"), "damaged").unwrap();
        store.recover(&mut Data).unwrap();
        store.uninstall(&id, &mut Data).unwrap();
    }
    if matches!(op, Op::Reinstall | Op::DeleteDamaged) {
        fs::write(module_dir.join("snapshots.json"), "damaged").unwrap();
        fs::write(module_dir.join("retained.json"), "damaged").unwrap();
    }
    if op == Op::RetryDelete {
        let result = store.delete_data(&id, &mut Broken { ..UNDISCARDABLE });
        assert!(result.is_err());
    }
    // Operations that a failing hook left unfinished.
    let mut stuck = Broken { ..STUCK };
    match op {
        Op::AbandonRestore => {
            assert!(store.restore_preserved(&id, 2, &mut stuck).is_err());
        }
        Op::AbandonRollback => {
            let trust = inputs(path, "1.0.0").trust;
            assert!(store.rollback(&id, &trust, &mut stuck).is_err());
        }
        Op::AbandonInstall => {
            let inputs = inputs(path, "2.0.0");
            let result = store.install(
                &inputs.release,
                &inputs.trust,
                &inputs.bytes[..],
                now(),
                &mut stuck,
            );
            assert!(result.is_err());
        }
        _ => {}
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
    let (active, damaged) = match store.active(&id) {
        Ok(active) => (active, false),
        Err(StoreError::Corrupted(_)) => (None, true),
        Err(error) => panic!("{error}"),
    };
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
    // A damaged module's folders are left alone.
    if damaged {
        out = "damaged".into();
    } else {
        assert_eq!(versions, referenced, "version folders do not match");
    }
    let data = store.data_dir(&id);
    let record = |name: &str| fs::read_to_string(module.join(name)).ok();
    format!(
        "{out} | journal={} data={:?} state={:?} snapshots={:?} held={} owner={:?} deletion={:?}",
        module.join("journal.json").exists(),
        data.exists(),
        fs::read_to_string(data.join(STATE)).ok(),
        snapshots(&data),
        record("snapshots.json").unwrap_or_else(|| "[]".into()),
        // A record of no data says the same as no record.
        record("retained.json").filter(|r| !r.contains("\"absent\"")),
        record("deletion.json"),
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
    let failed = store(dir).recover(&mut Data).unwrap().failed;
    // Damage that was there before stays reported; nothing else may fail.
    assert!(
        (failed.iter()).all(|(_, e)| matches!(e, StoreError::Corrupted(_))),
        "{failed:?}"
    );
}

/// Crashes `op` everywhere it can and returns the steps that were reached.
/// `committed(step, nth)` says whether the new state must be the result.
fn every_crash(op: Op, committed: impl Fn(&str, usize) -> bool) -> BTreeSet<&'static str> {
    let template = prepare(op);
    let (old, new) = {
        let dir = duplicate(&template);
        // Recovery rebuilds damaged bookkeeping, so that is what "old" means.
        if matches!(op, Op::Reinstall | Op::DeleteDamaged) {
            recover(dir.path());
        }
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
    assert_eq!(reached, BTreeSet::from(DELETE_STEPS));
}

const DELETE_STEPS: [&str; 4] = [
    "write.before-rename",
    "delete.marked",
    "delete.discarded",
    "delete.data",
];

#[test]
fn deleting_data_over_damaged_records() {
    let reached = every_crash(Op::DeleteDamaged, journalled);
    let mut expected = BTreeSet::from(DELETE_STEPS);
    expected.insert("record.quarantined");
    assert_eq!(reached, expected);
}

#[test]
fn retrying_an_unfinished_deletion() {
    // The next recovery finishes it wherever this one stopped.
    let reached = every_crash(Op::RetryDelete, |_, _| true);
    assert_eq!(reached, BTreeSet::from(["write.before-rename"]));
}

#[test]
fn superseding_a_revoked_pending_version() {
    // The one write after the commit point forgets the superseding snapshot.
    let committed = |step: &str, nth| {
        install_committed(step, nth) || (step == "write.before-rename" && nth == 7)
    };
    let reached = every_crash(Op::Supersede, committed);
    assert_eq!(reached, BTreeSet::from(INSTALL_STEPS));
}

#[test]
fn repair_of_a_damaged_module() {
    let reached = every_crash(Op::Repair, install_committed);
    assert_eq!(reached, BTreeSet::from(INSTALL_STEPS));
}

#[test]
fn uninstall_of_a_damaged_module() {
    let reached = every_crash(Op::UninstallDamaged, journalled);
    let expected = [
        "write.before-rename",
        "uninstall.journal",
        "uninstall.deactivated",
    ];
    assert_eq!(reached, BTreeSet::from(expected));
}

#[test]
fn recovery_of_a_damaged_journal() {
    // The next recovery finishes the quarantine wherever it stopped.
    let reached = every_crash(Op::Quarantine, |_, _| true);
    assert_eq!(reached, BTreeSet::from(["write.before-rename"]));
}

#[test]
fn restore_of_a_preserved_snapshot() {
    // The number is taken before the journal is written.
    let committed = |step: &str, nth| !(step == "write.before-rename" && nth <= 2);
    let reached = every_crash(Op::Restore, committed);
    let expected = [
        "write.before-rename",
        "restore.journal",
        "restore.preserved",
        "restore.kept",
        "restore.restored",
        "restore.recorded",
    ];
    assert_eq!(reached, BTreeSet::from(expected));
}

#[test]
fn reinstall_over_damaged_bookkeeping() {
    let reached = every_crash(Op::Reinstall, install_committed);
    let mut expected = BTreeSet::from(INSTALL_STEPS);
    expected.insert("record.quarantined");
    assert_eq!(reached, expected);
}

/// The hook stays broken through every restart until the user gives up.
/// `untouched(step, nth)` says whether nothing may have changed yet.
fn every_crash_while_stuck(
    op: Op,
    hook: &Broken,
    abandons: bool,
    untouched: impl Fn(&str, usize) -> bool,
) -> BTreeSet<&'static str> {
    let template = prepare(op);
    let recover = |dir: &Path| {
        let mut broken = Broken { ..*hook };
        store(dir).recover(&mut broken).unwrap();
        if abandons && store(dir).abandon(&id(MODULE), &mut broken).is_ok() {
            store(dir).recover(&mut broken).unwrap();
        }
    };
    let (old, new) = {
        let dir = duplicate(&template);
        // An unfinished operation cannot be observed.
        let journal = dir
            .path()
            .join("store/modules")
            .join(MODULE)
            .join("journal.json");
        let old = (!journal.exists()).then(|| observe(dir.path()));
        run(op, dir.path()).unwrap();
        (old, observe(dir.path()))
    };
    let mut reached = BTreeSet::new();
    for step in STEPS {
        for nth in 1.. {
            let dir = duplicate(&template);
            if !crash(op, step, nth, dir.path()) {
                break;
            }
            reached.insert(*step);
            recover(dir.path());
            let expected = match &old {
                Some(old) if untouched(step, nth) => old,
                _ => &new,
            };
            assert_eq!(&observe(dir.path()), expected, "{op:?} {step} #{nth}");
            recover(dir.path());
            assert_eq!(&observe(dir.path()), expected, "recovery is not idempotent");
        }
    }
    reached
}

#[test]
fn abandoning_what_cannot_finish() {
    // `abandon` first replays the unfinished operation up to where it fails.
    let cases: [(Op, &[&str]); 3] = [
        (Op::AbandonRestore, &["restore.journal", "restore.kept"]),
        (Op::AbandonRollback, &["rollback.journal"]),
        (Op::AbandonInstall, &[]),
    ];
    for (op, replayed) in cases {
        let reached = every_crash_while_stuck(op, &STUCK, true, |_, _| false);
        let mut expected = BTreeSet::from(["write.before-rename", "abandon.marked"]);
        expected.extend(replayed);
        assert_eq!(reached, expected, "{op:?}");
    }
}

#[test]
fn dropping_a_restore_that_cannot_preserve() {
    let op = Op::UnpreservableRestore;
    let reached = every_crash_while_stuck(op, &UNPRESERVABLE, false, |_, _| false);
    let expected = ["write.before-rename", "restore.journal", "restore.dropping"];
    assert_eq!(reached, BTreeSet::from(expected));
}

#[test]
fn deleting_data_past_a_snapshot_that_cannot_be_discarded() {
    let before_journal = |step: &str, nth| step == "write.before-rename" && nth == 1;
    let reached = every_crash_while_stuck(Op::StuckDelete, &UNDISCARDABLE, false, before_journal);
    assert_eq!(reached, BTreeSet::from(DELETE_STEPS));
}

/// Wherever the deletion stopped, the recovery that resumes it says the same.
#[test]
fn a_resumed_deletion_reports_what_is_left() {
    let template = prepare(Op::StuckDelete);
    for step in DELETE_STEPS {
        for nth in 1.. {
            let dir = duplicate(&template);
            if !crash(Op::StuckDelete, step, nth, dir.path()) {
                break;
            }
            let report = store(dir.path())
                .recover(&mut Broken { ..UNDISCARDABLE })
                .unwrap();
            if step == "write.before-rename" && nth == 1 {
                assert!(report.failed.is_empty());
                continue;
            }
            assert!(
                matches!(
                    &report.failed[..],
                    [(_, StoreError::DeletionIncomplete { leftovers, unlisted: false, .. })]
                        if leftovers.len() == 1
                ),
                "{step} #{nth}: {:?}",
                report.failed
            );
        }
    }
}

#[test]
fn replacing_a_damaged_sequence() {
    for (step, nth) in [("record.quarantined", 1), ("write.before-rename", 2)] {
        let dir = prepare(Op::Update);
        let module = dir.path().join("store/modules").join(MODULE);
        fs::write(module.join("sequence.json"), "damaged").unwrap();
        let old = observe(dir.path());
        assert!(crash(Op::Update, step, nth, dir.path()), "{step}");
        recover(dir.path());
        assert_eq!(observe(dir.path()), old, "{step}");
        run(Op::Update, dir.path()).unwrap();
        let number = fs::read_to_string(module.join("sequence.json")).unwrap();
        assert!(number.parse::<u64>().unwrap() > 1_000_000_000_000);
    }
}

/// A second crash while undoing a half-finished install.
#[test]
fn crash_during_recovery() {
    for op in [Op::Update, Op::Supersede, Op::Repair] {
        let template = prepare(op);
        let old = observe(duplicate(&template).path());
        for step in ["abort.restored", "abort.discarded"] {
            let dir = duplicate(&template);
            assert!(crash(op, "install.migrated", 1, dir.path()));
            assert!(crash(Op::Recover, step, 1, dir.path()), "{op:?} {step}");
            recover(dir.path());
            assert_eq!(observe(dir.path()), old, "{op:?} {step}");
        }
    }
}

/// The user's data, in the folder and in a snapshot that the hook holds outside
/// it, with the module uninstalled.
fn prepare_private(op: Op) -> tempfile::TempDir {
    let dir = prepare(Op::Confirm);
    let path = dir.path();
    fs::create_dir(path.join("external")).unwrap();
    let mut store = store(path);
    let id = id(MODULE);
    store.confirm(&id, &mut private(path, true, false)).unwrap();
    store.uninstall(&id, &mut Data).unwrap();
    fs::write(store.data_dir(&id).join(STATE), SECRET).unwrap();
    fs::write(path.join("external/1"), SECRET).unwrap();
    if matches!(op, Op::RetryPrivate | Op::ResolvePrivate) {
        let result = store.delete_data(&id, &mut private(path, true, false));
        assert!(result.is_err());
    }
    if op == Op::ResolvePrivate {
        let module = path.join("store/modules").join(MODULE);
        fs::write(module.join("deletion.json"), "damaged").unwrap();
    }
    dir
}

const SECRET: &str = "delete me";

fn remains(store: &PackageStore, dir: &Path) -> bool {
    store.data_dir(&id(MODULE)).join(STATE).exists()
        || fs::read_dir(dir.join("external")).unwrap().count() > 0
}

/// [`External`] with a migration that keeps the data it finds, so that an
/// install taking over old data shows.
struct Keeps(External);

impl Migration for Keeps {
    fn holds_data(&mut self, _: &ModuleId) -> io::Result<bool> {
        Ok(false)
    }
    fn erase(&mut self, _: &ModuleId) -> io::Result<()> {
        Ok(())
    }
    fn list(&mut self, module: &ModuleId, data_dir: &Path) -> io::Result<Vec<u64>> {
        self.0.list(module, data_dir)
    }
    fn preserve(&mut self, step: &MigrationStep) -> io::Result<()> {
        self.0.preserve(step)
    }
    fn migrate(&mut self, _: &MigrationStep) -> io::Result<()> {
        Ok(())
    }
    fn restore(&mut self, step: &MigrationStep) -> io::Result<()> {
        self.0.restore(step)
    }
    fn discard(&mut self, step: &MigrationStep) -> io::Result<()> {
        self.0.discard(step)
    }
}

/// An install, plain or adopting, is refused or does not get the old data.
fn refused_or_fresh(dir: &tempfile::TempDir, discard: bool, list: bool) {
    for unknown in [UnknownData::Refuse, UnknownData::Adopt] {
        let copy = duplicate(dir);
        let inputs = inputs(copy.path(), "1.0.0");
        let mut installing = store(copy.path());
        let installed = installing.install_with(
            &inputs.release,
            &inputs.trust,
            &inputs.bytes[..],
            now(),
            unknown,
            &mut Keeps(private(copy.path(), discard, list)),
        );
        if installed.is_ok() {
            let state = installing.data_dir(&id(MODULE)).join(STATE);
            let state = fs::read_to_string(state).unwrap_or_default();
            assert_ne!(state, SECRET, "data came back");
        }
    }
}

/// `requested` says whether the deletion was on record when the process died.
fn check_deletion(dir: &tempfile::TempDir, requested: bool, discard: bool, list: bool) {
    let path = dir.path();
    let id = id(MODULE);
    let mut hook = private(path, discard, list);
    // Before recovery has had a chance to remove anything.
    if requested && !discard && !list {
        refused_or_fresh(dir, discard, list);
    }
    let mut store = store(path);
    let failed = store.recover(&mut hook).unwrap().failed;
    if !requested {
        return;
    }
    // No report means nothing is left.
    assert!(
        !failed.is_empty() || !remains(&store, path),
        "completion with data"
    );
    // Nothing that existed can be put back.
    for snapshot in store.preserved(&id, &mut hook).unwrap_or_default() {
        let restored = store.restore_preserved(&id, snapshot.number, &mut hook);
        assert!(restored.is_err(), "restored {}", snapshot.number);
    }
    // Nor handed to a new install, however it asks.
    refused_or_fresh(dir, discard, list);
    // Deleting again, with a working hook, always gets there.
    let mut working = private(path, false, false);
    if store.active(&id).is_err() {
        let _ = store.recover(&mut working);
        store.uninstall(&id, &mut working).unwrap();
    }
    store.delete_data(&id, &mut working).unwrap();
    assert!(!remains(&store, path), "completion with data");
    assert!(store.recover(&mut working).unwrap().failed.is_empty());
}

/// Kills the process at every step of a deletion, then damages or removes each
/// record in turn and lets recovery meet a hook that works or does not.
#[test]
fn no_crash_or_damage_completes_a_deletion_early_or_brings_data_back() {
    const RECORDS: [&str; 6] = [
        "active.json",
        "retained.json",
        "snapshots.json",
        "sequence.json",
        "deletion.json",
        "journal.json",
    ];
    // Losing the deletion record itself loses the request.
    let damage = (RECORDS.iter().map(|r| Some((*r, true))))
        .chain(
            (RECORDS.iter())
                .filter(|r| **r != "deletion.json")
                .map(|r| Some((*r, false))),
        )
        .chain([None])
        .collect::<Vec<_>>();
    let mut crashes = 0;
    for op in [
        Op::DeletePrivate,
        Op::KeptPrivate,
        Op::RetryPrivate,
        Op::ResolvePrivate,
    ] {
        let template = prepare_private(op);
        for step in STEPS {
            for nth in 1.. {
                let crashed = duplicate(&template);
                if !crash(op, step, nth, crashed.path()) {
                    break;
                }
                crashes += 1;
                let module = crashed.path().join("store/modules").join(MODULE);
                let requested = module.join("deletion.json").exists();
                for damage in &damage {
                    for (discard, list) in [(false, false), (true, false), (false, true)] {
                        let dir = duplicate(&crashed);
                        let module = dir.path().join("store/modules").join(MODULE);
                        match damage {
                            Some((name, true)) => fs::write(module.join(name), "{").unwrap(),
                            Some((name, false)) => {
                                let _ = fs::remove_file(module.join(name));
                            }
                            None => {}
                        }
                        eprintln!("{op:?} {step} #{nth} {damage:?} {discard} {list}");
                        check_deletion(&dir, requested, discard, list);
                    }
                }
            }
        }
    }
    assert!(crashes >= 16, "{crashes}");
}
