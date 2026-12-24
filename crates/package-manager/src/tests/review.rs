//! Regressions for the findings of the independent review of 53e23fa.

use std::{fs, path::PathBuf};

use qne_core::module_state::{Health, UpdateStatus};
use serde_json::{Value, json};

use super::{
    failpoints::{self, Action},
    kit::*,
};
use crate::{
    ArchiveError, Limits, PackageStore, ResolveError, StoreError, TrustError, TrustStore,
    archive::extract, plan,
};

const A: &str = "official.alpha";
const B: &str = "official.beta";

struct World {
    registry: Registry,
    dir: tempfile::TempDir,
    store: PackageStore,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = PackageStore::open(&dir.path().join("store"), Limits::default()).unwrap();
        Self {
            registry: Registry::new(),
            dir,
            store,
        }
    }

    fn install(&mut self, spec: &Spec) -> Result<(), StoreError> {
        let package = spec.package();
        let offer = self.registry.offer(&package);
        self.store
            .install(
                &offer.release,
                &offer.trust,
                &package.bytes[..],
                now(),
                &mut Data,
            )
            .map(drop)
    }

    fn add(&mut self, spec: &Spec) {
        self.install(spec).unwrap();
        self.store.confirm(&id(spec.module()), &mut Data).unwrap();
    }

    /// A trust store whose catalog revokes `versions` of alpha.
    fn revoking(&self, name: &str, versions: &str) -> TrustStore {
        let dir = self.dir.path().join(name);
        let mut trust = TrustStore::open(&dir, &self.registry.root()).unwrap();
        let catalog = catalog_payload(1, vec![], vec![revocation(A, versions)]);
        trust
            .update_catalog(&self.registry.catalog(&catalog), now())
            .unwrap();
        trust
    }

    fn record(&self, module: &str, name: &str) -> PathBuf {
        self.dir
            .path()
            .join("store/modules")
            .join(module)
            .join(name)
    }

    fn health(&self, trust: &TrustStore) -> Vec<(String, Health)> {
        (self.store.health(trust).unwrap().into_iter())
            .map(|(id, health)| (id.to_string(), health))
            .collect()
    }

    fn data(&self, module: &str) -> Option<String> {
        fs::read_to_string(self.store.data_dir(&id(module)).join(STATE)).ok()
    }
}

fn a(version: &str) -> Spec {
    Spec::new(A, version)
}

fn needing_beta(version: &str) -> Spec {
    a(version).with("dependencies", json!({B: "^1"}))
}

#[test]
fn a_rollback_target_keeps_its_dependencies_alive() {
    let mut w = World::new();
    w.add(&Spec::new(B, "1.0.0"));
    w.add(&needing_beta("1.0.0"));
    w.install(&a("1.1.0")).unwrap();
    assert!(matches!(
        w.store.uninstall(&id(B), &mut Data),
        Err(StoreError::RequiredBy(_))
    ));
    assert!(matches!(
        w.install(&Spec::new(B, "2.0.0")),
        Err(StoreError::RequiredBy(_))
    ));
    // If the dependency is gone anyway, the rollback itself refuses.
    fs::write(w.record(B, "active.json"), "damaged").unwrap();
    let trust = w.revoking("t", "=9.0.0");
    assert!(matches!(
        w.store.rollback(&id(A), &trust, &mut Data),
        Err(StoreError::Corrupted(_))
    ));
    fs::remove_file(w.record(B, "active.json")).unwrap();
    assert!(matches!(
        w.store.rollback(&id(A), &trust, &mut Data),
        Err(StoreError::MissingDependency(..))
    ));
}

#[test]
fn a_revocation_after_authorization_stops_the_install() {
    let mut w = World::new();
    let package = a("1.0.0").package();
    let offer = w.registry.offer(&package);
    let revoked = w.revoking("t", "*");
    let mut withdrawn = TrustStore::open(&w.dir.path().join("w"), &w.registry.root()).unwrap();
    withdrawn
        .update_catalog(
            &w.registry.catalog(&catalog_payload(1, vec![], vec![])),
            now(),
        )
        .unwrap();
    for (trust, expected) in [
        (&revoked, "unknown-release"),
        (&withdrawn, "unknown-release"),
    ] {
        let result = (w.store).install(&offer.release, trust, &package.bytes[..], now(), &mut Data);
        assert!(matches!(&result, Err(StoreError::Trust(e)) if e.code() == expected));
    }
    let listed = catalog_payload(
        2,
        vec![module(A, "qne-official", vec![package.release()])],
        vec![revocation(A, "*")],
    );
    let mut trust = offer.trust;
    trust
        .update_catalog(&w.registry.catalog(&listed), now())
        .unwrap();
    let result = (w.store).install(&offer.release, &trust, &package.bytes[..], now(), &mut Data);
    assert!(matches!(
        result,
        Err(StoreError::Trust(TrustError::Revoked(_)))
    ));
    assert!(w.store.installed().unwrap().is_empty());
}

#[test]
fn an_installed_revoked_version_is_reported() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.add(&Spec::new(B, "1.0.0").with("dependencies", json!({A: "^1"})));
    let trust = w.revoking("t", "=1.0.0");
    let installed = w.store.installed().unwrap();

    let package = a("1.0.0").package();
    let mut listed = TrustStore::open(&w.dir.path().join("l"), &w.registry.root()).unwrap();
    let catalog = catalog_payload(
        1,
        vec![
            module(A, "qne-official", vec![package.release()]),
            module(
                B,
                "qne-official",
                vec![Spec::new(B, "1.0.0").package().release()],
            ),
        ],
        vec![revocation(A, "=1.0.0")],
    );
    listed
        .update_catalog(&w.registry.catalog(&catalog), now())
        .unwrap();
    for at in [now(), later()] {
        let check = listed.check_update(&id(A), &"1.0.0".parse().unwrap(), &environment(), at);
        assert!(check.revoked.is_some());
        assert_ne!(check.status, UpdateStatus::Current);
    }
    // Asked for directly, and reached as a dependency.
    for wanted in [A, B] {
        let result = plan(
            &listed,
            &environment(),
            now(),
            &id(wanted),
            &"*".parse().unwrap(),
            &installed,
            &|_, _| None,
        );
        assert!(
            matches!(result, Err(ResolveError::Revoked(..))),
            "{wanted}: {result:?}"
        );
    }
    assert_eq!(
        w.health(&trust),
        [
            (A.into(), Health::Revoked),
            (B.into(), Health::MissingDependency)
        ]
    );
    let c = Spec::new("official.gamma", "1.0.0").with("dependencies", json!({A: "^1"}));
    let package = c.package();
    let listed = catalog_payload(
        2,
        vec![module(c.module(), "qne-official", vec![package.release()])],
        vec![revocation(A, "=1.0.0")],
    );
    let mut trust = trust;
    trust
        .update_catalog(&w.registry.catalog(&listed), now())
        .unwrap();
    let release = authorize(&trust, &package);
    let result = (w.store).install(&release, &trust, &package.bytes[..], now(), &mut Data);
    assert!(matches!(
        result,
        Err(StoreError::Trust(TrustError::Revoked(_)))
    ));
}

#[test]
fn a_revoked_version_cannot_be_rolled_back_to() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&a("1.1.0")).unwrap();
    let both = w.revoking("t", "<2.0.0");
    assert!(matches!(
        w.store.rollback(&id(A), &both, &mut Data),
        Err(StoreError::Trust(TrustError::Revoked(_)))
    ));
    // Nothing runs, nothing is deleted.
    assert_eq!(w.health(&both), [(A.into(), Health::Revoked)]);
    assert_eq!(w.data(A).as_deref(), Some("1.1.0 1"));
    let active = w.store.active(&id(A)).unwrap().unwrap();
    assert!(active.previous.is_some() && !active.confirmed);
    let only_new = w.revoking("n", "=1.1.0");
    w.store.rollback(&id(A), &only_new, &mut Data).unwrap();
    assert_eq!(w.health(&only_new), [(A.into(), Health::Healthy)]);
}

#[test]
fn one_damaged_module_does_not_block_the_others() {
    for damaged in ["active.json", "journal.json"] {
        let mut w = World::new();
        let trust = w.revoking("t", "=9.0.0");
        w.add(&Spec::new(B, "1.0.0"));
        w.add(&Spec::new("official.gamma", "1.0.0").with("dependencies", json!({B: "^1"})));
        fs::write(w.record(B, damaged), [0; 16]).unwrap();

        let report = w.store.recover(&mut Data).unwrap().failed;
        assert!(
            matches!(&report[..], [(m, StoreError::Corrupted(_))] if m.as_str() == B),
            "{damaged}: {report:?}"
        );
        assert_eq!(
            w.health(&trust),
            [
                (B.into(), Health::Corrupted),
                ("official.gamma".into(), Health::MissingDependency)
            ]
        );
        // Still reported, and others work.
        assert_eq!(w.store.recover(&mut Data).unwrap().failed.len(), 1);
        w.add(&a("1.0.0"));
        w.add(&a("2.0.0"));
        w.store.uninstall(&id(A), &mut Data).unwrap();
        assert!(matches!(
            w.store.delete_data(&id(B), &mut Data),
            Err(StoreError::Corrupted(_))
        ));
        assert_eq!(w.data(B).as_deref(), Some("1.0.0 1"));
    }
}

#[test]
fn a_damaged_module_can_be_reinstalled() {
    let mut w = World::new();
    let v2 = a("2.0.0").with("dataSchemaVersion", json!(2));
    w.add(&v2);
    fs::write(w.record(A, "active.json"), "damaged").unwrap();
    // Its files still say who owns the data and in which schema.
    assert!(matches!(
        w.install(&a("3.0.0")),
        Err(StoreError::DataSchemaDowngrade { data: 2, .. })
    ));
    assert!(matches!(
        w.install(&v2.clone().with("publisher", Value::from("someone"))),
        Err(StoreError::NotOfficial | StoreError::PublisherChanged(_))
    ));
    w.add(&v2);
    let trust = w.revoking("t", "=9.0.0");
    assert_eq!(w.health(&trust), [(A.into(), Health::Healthy)]);
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
}

/// A repair that fails leaves the module damaged, its data as it was and the
/// owner still known.
#[test]
fn a_failed_repair_can_be_repeated() {
    let v2 = a("2.0.0").with("dataSchemaVersion", json!(2));
    for step in [
        "install.copied",
        "install.verified",
        "install.moved",
        "hook.mid-migrate",
        "install.migrated",
    ] {
        let mut w = World::new();
        w.add(&v2);
        fs::write(w.record(A, "active.json"), "damaged").unwrap();
        failpoints::arm(step, 1, Action::Fail);
        assert!(w.install(&v2).is_err(), "{step}");
        assert!(!failpoints::disarm(), "{step} was not reached");
        assert!(matches!(
            w.store.active(&id(A)),
            Err(StoreError::Corrupted(_))
        ));
        assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"), "{step}");
        assert!(matches!(
            w.install(&a("3.0.0")),
            Err(StoreError::DataSchemaDowngrade { .. })
        ));
        w.add(&v2);
    }
}

#[test]
fn a_damaged_module_can_be_uninstalled_keeping_data() {
    let mut w = World::new();
    w.add(&a("2.0.0").with("dataSchemaVersion", json!(2)));
    fs::write(w.record(A, "active.json"), "damaged").unwrap();
    w.store.uninstall(&id(A), &mut Data).unwrap();
    assert!(w.store.installed().unwrap().is_empty());
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
    assert!(matches!(
        w.install(&a("3.0.0")),
        Err(StoreError::DataSchemaDowngrade { .. })
    ));
}

/// The same bytes listed as a second version must not count as installed.
#[test]
fn a_refused_install_is_not_reported_as_success() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    let package = a("1.0.0").package();
    let mut release = package.release();
    release["version"] = json!("2.0.0");
    let mut trust = TrustStore::open(&w.dir.path().join("t"), &w.registry.root()).unwrap();
    let catalog = catalog_payload(1, vec![module(A, "qne-official", vec![release])], vec![]);
    trust
        .update_catalog(&w.registry.catalog(&catalog), now())
        .unwrap();
    let release = trust
        .authorize(&id(A), &"2.0.0".parse().unwrap(), &environment(), now())
        .unwrap();
    let result = (w.store).install(&release, &trust, &package.bytes[..], now(), &mut Data);
    assert!(
        matches!(result, Err(StoreError::Mismatch("version"))),
        "{result:?}"
    );
}

#[test]
fn a_directory_entry_cannot_carry_bytes() {
    let mut bytes = zip(&[
        Entry::new("manifest.json", b"{}"),
        Entry::new("d/", b"SECRETPAYLOAD").deflated(),
    ]);
    // Declare size and checksum zero in both headers of "d/", keeping the data.
    let headers: Vec<usize> = (0..bytes.len() - 4)
        .filter(|&i| matches!(&bytes[i..i + 4], [0x50, 0x4b, 3, 4] | [0x50, 0x4b, 1, 2]))
        .collect();
    for (at, crc, size) in [(headers[1], 14, 22), (headers[3], 16, 24)] {
        bytes[at + crc..at + crc + 4].fill(0);
        bytes[at + size..at + size + 4].fill(0);
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("p"), &bytes).unwrap();
    let result = extract(
        &dir.path().join("p"),
        &dir.path().join("o"),
        &Limits::default(),
    );
    assert!(matches!(result, Err(ArchiveError::Format(_))), "{result:?}");
}

#[test]
fn an_unreadable_cached_catalog_is_absent_but_still_the_floor() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let open = || TrustStore::open(dir.path(), &registry.root()).unwrap();
    let good = registry.catalog(&catalog_payload(5, vec![], vec![]));
    open().update_catalog(&good, now()).unwrap();

    let mut stricter = catalog_payload(5, vec![], vec![]);
    stricter["fromAnotherClient"] = json!(1);
    let state_path = dir.path().join("state.json");
    let state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    for cached in [
        "not an envelope".to_owned(),
        String::from_utf8(registry.catalog(&stricter)).unwrap(),
    ] {
        let mut state = state.clone();
        state["catalog"] = json!(cached);
        fs::write(&state_path, serde_json::to_vec(&state).unwrap()).unwrap();
        let mut trust = open();
        assert!(trust.catalog().is_none());
        let lower = registry.catalog(&catalog_payload(4, vec![], vec![]));
        assert!(matches!(
            trust.update_catalog(&lower, now()),
            Err(TrustError::Rollback { current: 5, .. })
        ));
        trust.update_catalog(&good, now()).unwrap();
        assert_eq!(trust.catalog().unwrap().version, 5);
    }
}

/// Holds the pre-update data through any damage until the user says otherwise.
#[test]
fn a_repair_never_touches_the_interrupted_updates_snapshot() {
    for damaged in ["journal.json", "active.json"] {
        let mut w = World::new();
        w.add(&a("1.0.0"));
        w.install(&a("2.0.0").with("dataSchemaVersion", json!(2)))
            .unwrap();
        fs::write(w.store.data_dir(&id(A)).join(STATE), "half-migrated").unwrap();
        fs::write(w.record(A, damaged), "{").unwrap();

        let report = w.store.recover(&mut Data).unwrap();
        assert_eq!(report.failed.len(), 1);
        let [(module, snapshot)] = &report.preserved[..] else {
            panic!("{damaged}: {report:?}");
        };
        let (module, snapshot) = (module.clone(), *snapshot);
        // Not restored on its own.
        assert_eq!(w.data(A).as_deref(), Some("half-migrated"));

        w.add(&a("2.0.0").with("dataSchemaVersion", json!(2)));
        let kept = snapshots(&w.store.data_dir(&id(A)));
        assert_eq!(kept, ["1.0.0 1"], "{damaged}");
        let report = w.store.recover(&mut Data).unwrap();
        assert_eq!(report.preserved, [(module.clone(), snapshot)]);
        w.store
            .discard_preserved(&module, snapshot, &mut Data)
            .unwrap();
        assert!(snapshots(&w.store.data_dir(&id(A))).is_empty());
        assert!(matches!(
            w.store.discard_preserved(&module, snapshot, &mut Data),
            Err(StoreError::NoSuchSnapshot)
        ));
    }
}

/// Folders left by a failed repair say nothing about the data.
#[test]
fn a_failed_repair_leaves_no_trace_of_its_version() {
    struct From(Option<(semver::Version, u32)>);
    impl crate::Migration for From {
        fn migrate(&mut self, step: &crate::MigrationStep) -> std::io::Result<()> {
            self.0.clone_from(&step.from);
            Ok(())
        }
        fn restore(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
            Ok(())
        }
        fn discard(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
            Ok(())
        }
    }
    let v2 = a("2.0.0").with("dataSchemaVersion", json!(2));
    for retry in [a("1.0.0"), v2.clone()] {
        let mut w = World::new();
        w.add(&a("1.0.0"));
        fs::write(w.record(A, "active.json"), "{").unwrap();
        failpoints::arm("install.migrated", 1, Action::Fail);
        assert!(w.install(&v2).is_err());
        let versions = w.record(A, "versions");
        assert_eq!(fs::read_dir(versions).unwrap().count(), 1);

        let package = retry.package();
        let offer = w.registry.offer(&package);
        let mut from = From(None);
        w.store
            .install(
                &offer.release,
                &offer.trust,
                &package.bytes[..],
                now(),
                &mut from,
            )
            .unwrap();
        assert_eq!(from.0, Some(("1.0.0".parse().unwrap(), 1)));
    }
}

#[test]
fn a_revoked_pending_version_can_be_superseded() {
    let v = |version: &str, schema: u32| a(version).with("dataSchemaVersion", json!(schema));
    let mut w = World::new();
    w.add(&v("1.0.0", 1));
    w.install(&v("2.0.0", 2)).unwrap();
    // Without a revocation the pending version still has to be settled.
    assert!(matches!(
        w.install(&v("3.0.0", 3)),
        Err(StoreError::Unconfirmed)
    ));

    let package = v("3.0.0", 3).package();
    let catalog = catalog_payload(
        1,
        vec![module(A, "qne-official", vec![package.release()])],
        vec![revocation(A, "=2.0.0")],
    );
    let mut trust = TrustStore::open(&w.dir.path().join("s3"), &w.registry.root()).unwrap();
    trust
        .update_catalog(&w.registry.catalog(&catalog), now())
        .unwrap();
    let release = authorize(&trust, &package);
    w.store
        .install(&release, &trust, &package.bytes[..], now(), &mut Data)
        .unwrap();
    let active = w.store.active(&id(A)).unwrap().unwrap();
    assert_eq!(active.current.version.to_string(), "3.0.0");
    assert_eq!(active.previous.unwrap().version.to_string(), "1.0.0");
    assert_eq!(snapshots(&w.store.data_dir(&id(A))), ["1.0.0 1"]);
    w.store.rollback(&id(A), &trust, &mut Data).unwrap();
    assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
    assert!(snapshots(&w.store.data_dir(&id(A))).is_empty());
}

/// A damaged snapshot list must not leave a module stuck for good.
#[test]
fn a_damaged_snapshot_list_can_still_be_cleared() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&a("2.0.0")).unwrap();
    fs::write(w.record(A, "snapshots.json"), "{").unwrap();
    w.store.confirm(&id(A), &mut Data).unwrap();
    // No safe number for another snapshot.
    assert!(matches!(
        w.install(&a("3.0.0")),
        Err(StoreError::Corrupted(_))
    ));
    w.store.uninstall(&id(A), &mut Data).unwrap();
    w.store.delete_data(&id(A), &mut Data).unwrap();
    w.add(&a("3.0.0"));
}
