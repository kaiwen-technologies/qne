//! Regressions for the findings of the independent review of 53e23fa.

use std::{fs, path::PathBuf};

use qne_core::module_state::{Health, UpdateStatus};
use serde_json::{Value, json};

use super::{
    failpoints::{self, Action},
    kit::*,
};
use crate::{
    ArchiveError, DataVersion, Limits, Migration, PackageStore, ResolveError, StoreError,
    TrustError, TrustStore, UnknownData, archive::extract, plan,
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

    /// Installs with the user's consent to take over unknown data.
    fn adopt(&mut self, spec: &Spec, migration: &mut dyn Migration) -> Result<(), StoreError> {
        let package = spec.package();
        let offer = self.registry.offer(&package);
        self.store
            .install_with(
                &offer.release,
                &offer.trust,
                &package.bytes[..],
                now(),
                UnknownData::Adopt,
                migration,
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

        let repair = a("2.0.0").with("dataSchemaVersion", json!(2));
        // Only the cut-off journal leaves the data unaccounted for.
        if damaged == "journal.json" {
            assert!(matches!(w.install(&repair), Err(StoreError::UnknownData)));
        }
        w.adopt(&repair, &mut Data).unwrap();
        w.store.confirm(&id(A), &mut Data).unwrap();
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
    struct From(crate::DataVersion);
    impl crate::Migration for From {
        fn holds_data(&mut self, _: &qne_core::ModuleId) -> std::io::Result<bool> {
            Ok(false)
        }
        fn erase(&mut self, _: &qne_core::ModuleId) -> std::io::Result<()> {
            Ok(())
        }
        fn list(
            &mut self,
            _: &qne_core::ModuleId,
            _: &std::path::Path,
        ) -> std::io::Result<Vec<u64>> {
            Ok(Vec::new())
        }
        fn preserve(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
            Ok(())
        }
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
        let mut from = From(crate::DataVersion::Absent);
        w.store
            .install(
                &offer.release,
                &offer.trust,
                &package.bytes[..],
                now(),
                &mut from,
            )
            .unwrap();
        let version = "1.0.0".parse().unwrap();
        assert_eq!(from.0, crate::DataVersion::Known { version, schema: 1 });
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

fn known(version: &str, schema: u32) -> DataVersion {
    DataVersion::Known {
        version: version.parse().unwrap(),
        schema,
    }
}

fn v2() -> Spec {
    a("2.0.0").with("dataSchemaVersion", json!(2))
}

#[test]
fn a_damaged_snapshot_list_never_blocks_a_module() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&a("2.0.0")).unwrap();
    fs::write(w.record(A, "snapshots.json"), "{broken").unwrap();
    w.store.confirm(&id(A), &mut Data).unwrap();
    fs::write(w.record(A, "snapshots.json"), "again").unwrap();
    w.add(&a("3.0.0"));
    assert_eq!(w.data(A).as_deref(), Some("3.0.0 1"));
    // Every damaged copy is kept.
    for (number, bytes) in [(1, "{broken"), (2, "again")] {
        let aside = w.record(A, &format!("snapshots.json.damaged-{number}"));
        assert_eq!(fs::read_to_string(aside).unwrap(), bytes);
    }
}

/// Alpha uninstalled after a damaged journal cut off the update to 2.0.0: the
/// data is 2.0.0's, and snapshot 2 preserves what 1.0.0 wrote.
fn set_aside() -> World {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&v2()).unwrap();
    fs::write(w.record(A, "journal.json"), "{").unwrap();
    w.store.recover(&mut Data).unwrap();
    w.store.uninstall(&id(A), &mut Data).unwrap();
    w
}

fn listed(w: &mut World) -> Vec<(u64, DataVersion)> {
    (w.store.preserved(&id(A), &mut Data).unwrap().into_iter())
        .map(|s| (s.number, s.data.version))
        .collect()
}

#[test]
fn a_rebuilt_index_claims_only_what_is_on_disk() {
    let mut w = set_aside();
    assert_eq!(listed(&mut w), [(2, known("1.0.0", 1))]);
    for damage in [Some("{"), None] {
        match damage {
            Some(bytes) => fs::write(w.record(A, "snapshots.json"), bytes).unwrap(),
            None => fs::remove_file(w.record(A, "snapshots.json")).unwrap(),
        }
        assert_eq!(listed(&mut w), [(2, DataVersion::Unknown)]);
    }
}

#[test]
fn an_unfinished_update_proves_what_its_snapshot_holds() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&v2()).unwrap();
    fs::write(w.record(A, "snapshots.json"), "{").unwrap();
    assert_eq!(listed(&mut w), []);
    // Once the record is damaged too, the rebuilt entry still knows.
    fs::write(w.record(A, "active.json"), "damaged").unwrap();
    assert_eq!(listed(&mut w), [(2, known("1.0.0", 1))]);
}

#[test]
fn restoring_is_explicit_and_keeps_what_it_replaces() {
    let mut w = set_aside();
    assert!(matches!(
        w.store.restore_preserved(&id(A), 9, &mut Data),
        Err(StoreError::NoSuchSnapshot)
    ));
    let kept = w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
    let data = w.store.data_dir(&id(A));
    assert_eq!(snapshots(&data), ["1.0.0 1", "2.0.0 2"]);
    // What was replaced was set aside as unknown, and can come back.
    assert_eq!(
        listed(&mut w),
        [(2, known("1.0.0", 1)), (kept, DataVersion::Unknown)]
    );
    // The restored version is what the next install is held against.
    w.add(&a("1.0.0"));
    assert!(matches!(
        w.store.restore_preserved(&id(A), kept, &mut Data),
        Err(StoreError::StillInstalled)
    ));
    assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
}

#[test]
fn unknown_data_can_still_be_restored_and_adopted() {
    let mut w = set_aside();
    fs::write(w.record(A, "snapshots.json"), "{").unwrap();
    fs::write(w.record(A, "retained.json"), "gone").unwrap();
    w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
    let aside = w.record(A, "retained.json.damaged-1");
    assert_eq!(fs::read_to_string(aside).unwrap(), "gone");

    let mut hook = Seen(DataVersion::Absent);
    assert!(matches!(
        w.install(&a("1.0.0")),
        Err(StoreError::UnknownData)
    ));
    w.adopt(&a("1.0.0"), &mut hook).unwrap();
    assert_eq!(hook.0, DataVersion::Unknown);
}

#[test]
fn a_snapshot_that_is_gone_is_not_restored() {
    let mut w = set_aside();
    fs::remove_file(w.store.data_dir(&id(A)).join("snapshot-2")).unwrap();
    assert!(matches!(
        w.store.restore_preserved(&id(A), 2, &mut Data),
        Err(StoreError::NoSuchSnapshot)
    ));
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
}

/// How far the cut-off operation got with the data cannot be known.
#[test]
fn a_damaged_journal_leaves_the_data_version_unknown() {
    let mut w = set_aside();
    let mut hook = Seen(DataVersion::Absent);
    w.adopt(&a("1.0.0"), &mut hook).unwrap();
    assert_eq!(hook.0, DataVersion::Unknown);
}

/// Records what a migration was told about the data.
struct Seen(DataVersion);

impl crate::Migration for Seen {
    fn holds_data(&mut self, _: &qne_core::ModuleId) -> std::io::Result<bool> {
        Ok(false)
    }
    fn erase(&mut self, _: &qne_core::ModuleId) -> std::io::Result<()> {
        Ok(())
    }
    fn list(
        &mut self,
        module: &qne_core::ModuleId,
        dir: &std::path::Path,
    ) -> std::io::Result<Vec<u64>> {
        Data.list(module, dir)
    }
    fn preserve(&mut self, step: &crate::MigrationStep) -> std::io::Result<()> {
        Data.preserve(step)
    }
    fn migrate(&mut self, step: &crate::MigrationStep) -> std::io::Result<()> {
        self.0.clone_from(&step.from);
        Ok(())
    }
    fn restore(&mut self, step: &crate::MigrationStep) -> std::io::Result<()> {
        Data.restore(step)
    }
    fn discard(&mut self, step: &crate::MigrationStep) -> std::io::Result<()> {
        Data.discard(step)
    }
}

const TOOL: &str = "community.tool";

fn tool(version: &str, publisher: &str, schema: u32) -> Spec {
    Spec::new(TOOL, version)
        .with("publisher", json!(publisher))
        .with("dataSchemaVersion", json!(schema))
}

/// Data whose record is damaged or gone is not another publisher's to take.
#[test]
fn unaccounted_data_needs_the_users_choice() {
    for damage in [Some("{"), None] {
        let mut w = World::new();
        w.add(&tool("2.0.0", "qne-official", 2));
        w.store.uninstall(&id(TOOL), &mut Data).unwrap();
        let record = w.record(TOOL, "retained.json");
        match damage {
            Some(bytes) => fs::write(&record, bytes).unwrap(),
            None => fs::remove_file(&record).unwrap(),
        }
        let other = tool("1.0.0", "someone", 1);
        assert!(matches!(w.install(&other), Err(StoreError::UnknownData)));
        assert_eq!(w.data(TOOL).as_deref(), Some("2.0.0 2"));

        // Choosing it is not the same as it having worked.
        let mut failing = Broken {
            migrate: true,
            ..Broken::default()
        };
        assert!(w.adopt(&other, &mut failing).is_err());
        assert_eq!(w.data(TOOL).as_deref(), Some("2.0.0 2"));
        assert!(matches!(w.install(&other), Err(StoreError::UnknownData)));

        let mut hook = Seen(DataVersion::Absent);
        w.adopt(&other, &mut hook).unwrap();
        assert_eq!(hook.0, DataVersion::Unknown);
    }
}

#[test]
fn a_record_of_no_data_is_not_mistaken_for_a_lost_one() {
    let mut w = World::new();
    w.install(&a("1.0.0")).unwrap();
    // A file the hook does not manage keeps the folder.
    fs::write(w.store.data_dir(&id(A)).join("cache"), "x").unwrap();
    w.store
        .rollback(&id(A), &w.revoking("t", "=9.0.0"), &mut Data)
        .unwrap();
    w.install(&a("1.0.0")).unwrap();
}

/// Alpha updated to 2.0.0, waiting for confirmation.
fn pending() -> World {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&v2()).unwrap();
    w
}

const STUCK: Broken = Broken {
    preserve: false,
    migrate: false,
    restore: true,
    discard: false,
    list: false,
};

#[test]
fn a_restore_that_cannot_preserve_gives_the_module_back() {
    let mut w = set_aside();
    let mut hook = Broken {
        preserve: true,
        ..Broken::default()
    };
    assert!(w.store.restore_preserved(&id(A), 2, &mut hook).is_err());
    assert_eq!(w.store.active(&id(A)).unwrap(), None);
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
    assert_eq!(listed(&mut w), [(2, known("1.0.0", 1))]);
    assert!(matches!(
        w.store.abandon(&id(A), &mut Data),
        Err(StoreError::NothingToAbandon)
    ));
}

#[test]
fn a_restore_that_cannot_finish_can_be_abandoned() {
    let mut w = set_aside();
    let mut hook = STUCK;
    assert!(w.store.restore_preserved(&id(A), 2, &mut hook).is_err());
    assert_eq!(w.store.recover(&mut hook).unwrap().failed.len(), 1);
    assert!(matches!(
        w.install(&v2()),
        Err(StoreError::RecoveryRequired(_))
    ));
    w.store.abandon(&id(A), &mut hook).unwrap();
    // Both the chosen snapshot and the replaced data are still there.
    let kept = snapshots(&w.store.data_dir(&id(A)));
    assert_eq!(kept, ["1.0.0 1", "2.0.0 2"]);
    assert_eq!(listed(&mut w).len(), 2);
    assert!(matches!(w.install(&v2()), Err(StoreError::UnknownData)));
    w.adopt(&v2(), &mut Data).unwrap();
}

#[test]
fn a_rollback_or_install_that_cannot_be_undone_can_be_abandoned() {
    for rolling_back in [true, false] {
        let mut w = pending();
        let mut hook = Broken {
            migrate: true,
            ..STUCK
        };
        if rolling_back {
            let trust = w.revoking("t", "=9.0.0");
            assert!(w.store.rollback(&id(A), &trust, &mut hook).is_err());
        } else {
            w.store.confirm(&id(A), &mut Data).unwrap();
            let package = a("3.0.0").with("dataSchemaVersion", json!(2)).package();
            let offer = w.registry.offer(&package);
            let result = w.store.install(
                &offer.release,
                &offer.trust,
                &package.bytes[..],
                now(),
                &mut hook,
            );
            assert!(result.is_err());
        }
        assert_eq!(w.store.recover(&mut hook).unwrap().failed.len(), 1);
        let before = snapshots(&w.store.data_dir(&id(A)));
        w.store.abandon(&id(A), &mut hook).unwrap();
        assert_eq!(snapshots(&w.store.data_dir(&id(A))), before);
        assert_eq!(listed(&mut w).len(), 1);
        // The old code must not run on what is there now.
        assert!(matches!(
            w.store.active(&id(A)),
            Err(StoreError::Corrupted(_))
        ));
        w.store.uninstall(&id(A), &mut Data).unwrap();
        let next = a("4.0.0").with("dataSchemaVersion", json!(2));
        assert!(matches!(w.install(&next), Err(StoreError::UnknownData)));
        w.adopt(&next, &mut Data).unwrap();
    }
}

#[test]
fn a_discarded_number_is_never_given_out_again() {
    let mut w = set_aside();
    let first = w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    w.store.discard_preserved(&id(A), first, &mut Data).unwrap();
    let state = w.store.data_dir(&id(A)).join(STATE);
    fs::write(&state, "newer user data").unwrap();
    let second = w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    assert!(second > first);
    assert!(matches!(
        w.store.discard_preserved(&id(A), first, &mut Data),
        Err(StoreError::NoSuchSnapshot)
    ));
    let kept = snapshots(&w.store.data_dir(&id(A)));
    assert_eq!(kept, ["1.0.0 1", "newer user data"]);
    // Also after the index is lost, and after the data is deleted.
    w.store
        .discard_preserved(&id(A), second, &mut Data)
        .unwrap();
    fs::remove_file(w.record(A, "snapshots.json")).unwrap();
    let third = w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    assert!(third > second);
    w.store.delete_data(&id(A), &mut Data).unwrap();
    w.install(&a("1.0.0")).unwrap();
    assert!(listed(&mut w).is_empty());
    let next = fs::read_to_string(w.record(A, "sequence.json")).unwrap();
    assert!(next.parse::<u64>().unwrap() > third);
}

#[test]
fn a_damaged_sequence_restarts_far_above() {
    let mut w = set_aside();
    fs::write(w.record(A, "sequence.json"), "{").unwrap();
    let kept = w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    assert!(kept > 1_000_000_000_000);
    let aside = w.record(A, "sequence.json.damaged-1");
    assert_eq!(fs::read_to_string(aside).unwrap(), "{");
}

/// A snapshot the store does not know of still holds somebody's data.
#[test]
fn an_unlisted_snapshot_is_never_overwritten() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&a("2.0.0")).unwrap();
    let stray = w.store.data_dir(&id(A)).join(format!("{SNAPSHOT}-7"));
    fs::write(&stray, "stray").unwrap();
    w.store.confirm(&id(A), &mut Data).unwrap();
    for version in ["3.0.0", "4.0.0", "5.0.0", "6.0.0", "7.0.0", "8.0.0"] {
        w.add(&a(version));
    }
    assert_eq!(fs::read_to_string(stray).unwrap(), "stray");
}

#[test]
fn a_rollback_without_its_snapshot_is_refused() {
    let mut w = pending();
    fs::remove_file(w.store.data_dir(&id(A)).join(format!("{SNAPSHOT}-2"))).unwrap();
    let trust = w.revoking("t", "=9.0.0");
    assert!(matches!(
        w.store.rollback(&id(A), &trust, &mut Data),
        Err(StoreError::NoSuchSnapshot)
    ));
    assert_eq!(
        w.store
            .active(&id(A))
            .unwrap()
            .unwrap()
            .current
            .version
            .major,
        2
    );
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
}

#[test]
fn a_journal_from_a_newer_app_is_left_alone() {
    let mut w = pending();
    let journal = w.record(A, "journal.json");
    let newer = r#"{"format":2,"operation":"something-new"}"#;
    fs::write(&journal, newer).unwrap();
    let record = fs::read(w.record(A, "active.json")).unwrap();
    let index = fs::read(w.record(A, "snapshots.json")).unwrap();
    let report = w.store.recover(&mut Data).unwrap();
    assert!(matches!(
        &report.failed[..],
        [(_, StoreError::UnsupportedJournal(_))]
    ));
    let trust = w.revoking("t", "=9.0.0");
    let module = id(A);
    let results = [
        w.install(&a("3.0.0")),
        w.store.confirm(&module, &mut Data),
        w.store.rollback(&module, &trust, &mut Data),
        w.store.uninstall(&module, &mut Data),
        w.store.delete_data(&module, &mut Data),
        w.store.restore_preserved(&module, 2, &mut Data).map(drop),
        w.store.discard_preserved(&module, 2, &mut Data),
        w.store.abandon(&module, &mut Data),
    ];
    for result in results {
        assert!(matches!(result, Err(StoreError::UnsupportedJournal(_))));
    }
    assert_eq!(w.health(&trust), [(A.to_owned(), Health::Corrupted)]);
    assert_eq!(fs::read_to_string(journal).unwrap(), newer);
    assert_eq!(fs::read(w.record(A, "active.json")).unwrap(), record);
    assert_eq!(fs::read(w.record(A, "snapshots.json")).unwrap(), index);
}

const UNDISCARDABLE: Broken = Broken {
    preserve: false,
    migrate: false,
    restore: false,
    discard: true,
    list: false,
};

const UNLISTABLE: Broken = Broken {
    preserve: false,
    migrate: false,
    restore: false,
    discard: false,
    list: true,
};

#[test]
fn a_snapshot_that_cannot_be_discarded_holds_nothing_up() {
    let mut w = pending();
    let mut hook = UNDISCARDABLE;
    w.store.confirm(&id(A), &mut hook).unwrap();
    assert!(w.store.active(&id(A)).unwrap().unwrap().confirmed);
    assert_eq!(listed(&mut w), [(2, known("1.0.0", 1))]);
    // Discarding it on request still says that it failed.
    assert!(w.store.discard_preserved(&id(A), 2, &mut hook).is_err());
    assert_eq!(listed(&mut w).len(), 1);
    w.store.uninstall(&id(A), &mut hook).unwrap();
    incomplete(w.store.delete_data(&id(A), &mut hook));
    assert!(!w.store.data_dir(&id(A)).exists());
    // What the hook would not remove is still accounted for.
    assert_eq!(listed(&mut w).len(), 1);
    w.install(&a("1.0.0")).unwrap();
}

/// The update failed and was undone; only tidying up failed. That must not
/// leave anything for `abandon` to throw away.
#[test]
fn an_undone_update_is_not_left_to_abandon() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    let mut hook = Broken {
        migrate: true,
        ..UNDISCARDABLE
    };
    let package = v2().package();
    let offer = w.registry.offer(&package);
    let result = w.store.install(
        &offer.release,
        &offer.trust,
        &package.bytes[..],
        now(),
        &mut hook,
    );
    assert!(result.is_err());
    assert!(matches!(
        w.store.abandon(&id(A), &mut hook),
        Err(StoreError::NothingToAbandon)
    ));
    let active = w.store.active(&id(A)).unwrap().unwrap();
    assert_eq!(active.current.version.major, 1);
    let record = fs::read_to_string(w.record(A, "retained.json")).unwrap();
    assert!(record.contains("1.0.0"), "{record}");
    assert_eq!(listed(&mut w), [(2, known("1.0.0", 1))]);
}

#[test]
fn abandoning_tries_to_recover_first() {
    let mut w = pending();
    let trust = w.revoking("t", "=9.0.0");
    let mut stuck = STUCK;
    assert!(w.store.rollback(&id(A), &trust, &mut stuck).is_err());
    // The hook works again, so the rollback is finished instead.
    assert!(matches!(
        w.store.abandon(&id(A), &mut Data),
        Err(StoreError::NothingToAbandon)
    ));
    assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
    assert_eq!(
        w.store
            .active(&id(A))
            .unwrap()
            .unwrap()
            .current
            .version
            .major,
        1
    );
}

#[test]
fn a_hook_that_cannot_list_keeps_a_verified_version_running() {
    let mut w = pending();
    fs::write(w.record(A, "snapshots.json"), "{").unwrap();
    let mut hook = UNLISTABLE;
    // What cannot be checked is refused rather than guessed.
    let trust = w.revoking("t", "=9.0.0");
    assert!(w.store.rollback(&id(A), &trust, &mut hook).is_err());
    w.store.confirm(&id(A), &mut hook).unwrap();
    assert!(w.store.active(&id(A)).unwrap().unwrap().confirmed);
    assert_eq!(
        fs::read_to_string(w.record(A, "snapshots.json")).unwrap(),
        "{"
    );
    // No safe number for another snapshot, so no update; the version stays.
    let package = a("3.0.0").with("dataSchemaVersion", json!(2)).package();
    let offer = w.registry.offer(&package);
    let result = w.store.install(
        &offer.release,
        &offer.trust,
        &package.bytes[..],
        now(),
        &mut hook,
    );
    assert!(result.is_err());
    assert_eq!(
        w.store
            .active(&id(A))
            .unwrap()
            .unwrap()
            .current
            .version
            .major,
        2
    );
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
    w.store.uninstall(&id(A), &mut hook).unwrap();
    incomplete(w.store.delete_data(&id(A), &mut hook));
}

/// A restore cut off before the data was touched, whose bookkeeping then
/// cannot be rebuilt.
#[test]
fn a_restore_that_cannot_record_what_it_preserved_is_dropped() {
    let mut w = set_aside();
    let mut failing = Broken {
        list: false,
        ..Broken::default()
    };
    failpoints::arm("restore.journal", 1, Action::Fail);
    assert!(w.store.restore_preserved(&id(A), 2, &mut failing).is_err());
    fs::write(w.record(A, "snapshots.json"), "{").unwrap();
    assert_eq!(
        w.store
            .recover(&mut Broken { ..UNLISTABLE })
            .unwrap()
            .failed
            .len(),
        2
    );
    assert_eq!(w.store.active(&id(A)).unwrap(), None);
    assert_eq!(w.data(A).as_deref(), Some("2.0.0 2"));
}

#[test]
fn a_missing_sequence_of_a_known_module_restarts_far_above() {
    let mut w = set_aside();
    fs::remove_file(w.record(A, "sequence.json")).unwrap();
    let kept = w.store.restore_preserved(&id(A), 2, &mut Data).unwrap();
    assert!(kept > 1_000_000_000_000);
}

/// The leftovers and whether there may be more.
fn incomplete(result: Result<(), StoreError>) -> (Vec<u64>, bool) {
    match result {
        Err(StoreError::DeletionIncomplete {
            leftovers,
            unlisted,
            ..
        }) => (leftovers, unlisted),
        other => panic!("{other:?}"),
    }
}

/// Alpha uninstalled, with one snapshot of private data that the hook holds
/// outside the data folder and has so far failed to discard.
fn kept_private() -> (World, External) {
    let mut w = World::new();
    let dir = w.dir.path().join("external");
    fs::create_dir(&dir).unwrap();
    let mut hook = External {
        dir,
        discard: false,
        list: false,
    };
    for version in ["1.0.0", "2.0.0"] {
        w.adopt(&a(version), &mut hook).unwrap();
        hook.discard = version == "2.0.0";
        w.store.confirm(&id(A), &mut hook).unwrap();
    }
    w.store.uninstall(&id(A), &mut hook).unwrap();
    (w, hook)
}

fn deleted_data_stays_deleted(w: &mut World, hook: &mut External) {
    let listed = w.store.preserved(&id(A), hook).unwrap();
    assert!(listed.iter().all(|s| s.delete_requested), "{listed:?}");
    assert!(matches!(
        w.store.restore_preserved(&id(A), 2, hook),
        Err(StoreError::DeletionRequested)
    ));
    assert_eq!(w.data(A), None);
}

#[test]
fn a_deletion_the_hook_cannot_finish_is_reported_and_retried() {
    let (mut w, mut hook) = kept_private();
    let result = w.store.delete_data(&id(A), &mut hook);
    assert_eq!(incomplete(result), (vec![2], false));
    assert_eq!(w.store.active(&id(A)).unwrap(), None);
    deleted_data_stays_deleted(&mut w, &mut hook);
    // The mark does not depend on the index.
    for damage in [Some("{"), None] {
        match damage {
            Some(bytes) => fs::write(w.record(A, "snapshots.json"), bytes).unwrap(),
            None => fs::remove_file(w.record(A, "snapshots.json")).unwrap(),
        }
        deleted_data_stays_deleted(&mut w, &mut hook);
    }
    let report = w.store.recover(&mut hook).unwrap();
    assert!(matches!(
        &report.failed[..],
        [(_, StoreError::DeletionIncomplete { .. })]
    ));
    // A reinstall neither takes it up nor makes it restorable.
    hook.discard = false;
    w.install(&a("1.0.0")).unwrap();
    w.store.confirm(&id(A), &mut Data).unwrap();
    assert!(w.store.recover(&mut hook).unwrap().failed.is_empty());
    assert!(!hook.dir.join("2").exists());
    assert!(w.store.preserved(&id(A), &mut hook).unwrap().is_empty());
    assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
}

#[test]
fn a_deletion_without_a_list_is_never_called_complete() {
    for index in ["intact", "damaged", "missing"] {
        let (mut w, mut hook) = kept_private();
        hook.discard = false;
        hook.list = true;
        let record = w.record(A, "snapshots.json");
        match index {
            "damaged" => fs::write(&record, "{").unwrap(),
            "missing" => fs::remove_file(&record).unwrap(),
            _ => {}
        }
        let result = w.store.delete_data(&id(A), &mut hook);
        assert_eq!(incomplete(result), (vec![], true), "{index}");
        if index == "damaged" {
            let aside = w.record(A, "snapshots.json.damaged-1");
            assert_eq!(fs::read_to_string(aside).unwrap(), "{");
        }
        let failed = w.store.recover(&mut hook).unwrap().failed;
        assert!(
            matches!(
                &failed[..],
                [(_, StoreError::DeletionIncomplete { .. }), ..]
            ),
            "{index}: {failed:?}"
        );
        hook.list = false;
        // What the index no longer named is still there, and still refused.
        assert_eq!(hook.dir.join("2").exists(), index != "intact");
        if index != "intact" {
            deleted_data_stays_deleted(&mut w, &mut hook);
        }
        assert!(w.store.recover(&mut hook).unwrap().failed.is_empty());
        assert_eq!(fs::read_dir(&hook.dir).unwrap().count(), 0, "{index}");
    }
}

#[test]
fn a_damaged_deletion_mark_refuses_restores_and_deletes_nothing() {
    let (mut w, mut hook) = kept_private();
    incomplete(w.store.delete_data(&id(A), &mut hook));
    fs::write(w.record(A, "deletion.json"), "{").unwrap();
    hook.discard = false;
    deleted_data_stays_deleted(&mut w, &mut hook);
    for _ in 0..2 {
        unverifiable(&mut w, &mut hook);
        assert!(hook.dir.join("2").exists());
    }
    let aside = w.record(A, "deletion.json.damaged-1");
    assert_eq!(fs::read_to_string(aside).unwrap(), "{");
    // Snapshots taken afterwards are not covered by the guess.
    w.adopt(&a("1.0.0"), &mut hook).unwrap();
    hook.discard = true;
    w.store.confirm(&id(A), &mut hook).unwrap();
    w.store.uninstall(&id(A), &mut hook).unwrap();
    let listed = w.store.preserved(&id(A), &mut hook).unwrap();
    let new = listed.iter().find(|s| !s.delete_requested).unwrap().number;
    w.store.restore_preserved(&id(A), new, &mut hook).unwrap();
}

#[test]
fn abandon_passes_on_an_incomplete_deletion() {
    let (mut w, mut hook) = kept_private();
    failpoints::arm("delete.marked", 1, Action::Fail);
    assert!(w.store.delete_data(&id(A), &mut hook).is_err());
    let result = w.store.abandon(&id(A), &mut hook);
    assert_eq!(incomplete(result), (vec![2], false));
}

#[test]
fn a_damaged_record_is_kept_aside_when_data_is_deleted() {
    // With and without a snapshot: rebuilding an index reads the data record.
    for mut w in [set_aside(), uninstalled()] {
        for name in ["snapshots.json", "retained.json"] {
            fs::write(w.record(A, name), "{").unwrap();
        }
        w.store.delete_data(&id(A), &mut Data).unwrap();
        for name in ["snapshots.json", "retained.json"] {
            let aside = w.record(A, &format!("{name}.damaged-1"));
            assert_eq!(fs::read_to_string(aside).unwrap(), "{");
        }
    }
}

/// Rollback is refused while the hook cannot list. Waiting works, and giving in
/// and confirming does not cost the copy that could not be checked.
#[test]
fn an_update_that_cannot_be_checked_can_wait_or_be_confirmed_safely() {
    for confirming in [false, true] {
        let mut w = pending();
        let trust = w.revoking("t", "=9.0.0");
        let mut hook = UNLISTABLE;
        assert!(w.store.rollback(&id(A), &trust, &mut hook).is_err());
        assert!(!w.store.active(&id(A)).unwrap().unwrap().confirmed);
        if confirming {
            w.store.confirm(&id(A), &mut hook).unwrap();
            assert_eq!(listed(&mut w), [(2, known("1.0.0", 1))]);
            assert_eq!(snapshots(&w.store.data_dir(&id(A))), ["1.0.0 1"]);
        } else {
            w.store.rollback(&id(A), &trust, &mut Data).unwrap();
            assert_eq!(w.data(A).as_deref(), Some("1.0.0 1"));
        }
    }
}

/// A damaged journal beside an unfinished deletion loses nothing: the record
/// alone says what is left, and the data does not come back.
#[test]
fn a_deletion_whose_journal_is_damaged_still_refuses_restoring() {
    let (mut w, mut hook) = kept_private();
    failpoints::arm("delete.marked", 1, Action::Fail);
    assert!(w.store.delete_data(&id(A), &mut hook).is_err());
    fs::write(w.record(A, "journal.json"), "{").unwrap();
    w.store.recover(&mut hook).unwrap();
    w.store.uninstall(&id(A), &mut hook).unwrap();
    assert!(matches!(
        w.store.restore_preserved(&id(A), 2, &mut hook),
        Err(StoreError::DeletionRequested)
    ));
    hook.discard = false;
    assert!(w.store.recover(&mut hook).unwrap().failed.is_empty());
    assert!(!hook.dir.join("2").exists());
}

fn unverifiable(w: &mut World, hook: &mut dyn Migration) {
    let failed = w.store.recover(hook).unwrap().failed;
    assert!(
        matches!(&failed[..], [(_, StoreError::DeletionUnverifiable(_))]),
        "{failed:?}"
    );
}

/// Alpha uninstalled, keeping private data.
fn uninstalled() -> World {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.store.uninstall(&id(A), &mut Data).unwrap();
    fs::write(w.store.data_dir(&id(A)).join("secret.txt"), "DELETE ME").unwrap();
    w
}

fn secret(w: &World) -> bool {
    w.store.data_dir(&id(A)).join("secret.txt").exists()
}

fn try_adopt(w: &mut World) -> Result<crate::Installed, StoreError> {
    let package = a("1.0.0").package();
    let offer = w.registry.offer(&package);
    w.store.install_with(
        &offer.release,
        &offer.trust,
        &package.bytes[..],
        now(),
        UnknownData::Adopt,
        &mut Data,
    )
}

fn data_remains(result: Result<(), StoreError>) -> bool {
    matches!(
        result,
        Err(StoreError::DeletionIncomplete {
            data_remains: true,
            ..
        })
    )
}

/// The request is on disk before anything is touched, and needs no journal.
#[test]
fn an_interrupted_deletion_lets_nothing_move_into_the_data_folder() {
    for step in ["delete.marked", "delete.discarded"] {
        let mut w = uninstalled();
        failpoints::arm(step, 1, Action::Fail);
        assert!(w.store.delete_data(&id(A), &mut Data).is_err());
        assert!(!w.record(A, "journal.json").exists());
        assert!(secret(&w), "{step}");
        assert!(data_remains(try_adopt(&mut w).map(drop)), "{step}");
        assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
        assert!(!w.store.data_dir(&id(A)).exists(), "{step}");
        w.install(&a("1.0.0")).unwrap();
    }
}

#[test]
fn a_data_folder_that_cannot_be_removed_is_reported_and_blocks_installing() {
    let mut w = uninstalled();
    let held = w.store.data_dir(&id(A)).join("secret.txt");
    // Readable by others, but not deletable while open.
    let open =
        std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 1)
            .open(&held)
            .unwrap();
    assert!(data_remains(w.store.delete_data(&id(A), &mut Data)));
    assert_eq!(w.store.recover(&mut Data).unwrap().failed.len(), 1);
    assert!(data_remains(try_adopt(&mut w).map(drop)));
    drop(open);
    assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
    assert!(!secret(&w));
}

#[test]
fn the_data_of_a_reinstall_is_not_removed_by_an_earlier_deletion() {
    let (mut w, mut hook) = kept_private();
    incomplete(w.store.delete_data(&id(A), &mut hook));
    w.adopt(&a("1.0.0"), &mut hook).unwrap();
    hook.discard = false;
    let data = w.data(A);
    assert!(data.is_some());
    assert!(w.store.recover(&mut hook).unwrap().failed.is_empty());
    assert_eq!(w.data(A), data);
}

/// Nobody knows whether the damaged record had done its work, so data that is
/// there is neither removed nor handed to anyone without the user's word.
#[test]
fn a_damaged_unfinished_deletion_waits_for_the_user() {
    for keep in [false, true] {
        let mut w = uninstalled();
        failpoints::arm("delete.marked", 1, Action::Fail);
        assert!(w.store.delete_data(&id(A), &mut Data).is_err());
        fs::write(w.record(A, "deletion.json"), "{").unwrap();
        unverifiable(&mut w, &mut Data);
        assert!(secret(&w));
        assert!(matches!(
            try_adopt(&mut w),
            Err(StoreError::DeletionUnverifiable(_))
        ));
        if keep {
            w.store.keep_after_damaged_deletion(&id(A)).unwrap();
            assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
            try_adopt(&mut w).unwrap();
        } else {
            w.store.delete_data(&id(A), &mut Data).unwrap();
            assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
        }
        assert_eq!(secret(&w), keep);
        assert!(matches!(
            w.store.keep_after_damaged_deletion(&id(A)),
            Err(StoreError::NothingToResolve)
        ));
    }
}

#[test]
fn keeping_after_a_damaged_record_makes_snapshots_restorable_again() {
    let mut w = set_aside();
    w.store.delete_data(&id(A), &mut Data).unwrap();
    w.adopt(&a("1.0.0"), &mut Data).unwrap();
    w.store.confirm(&id(A), &mut Data).unwrap();
    w.install(&v2()).unwrap();
    fs::write(w.record(A, "journal.json"), "{").unwrap();
    w.store.recover(&mut Data).unwrap();
    w.store.uninstall(&id(A), &mut Data).unwrap();
    fs::write(w.record(A, "deletion.json"), "{").unwrap();
    let number = listed(&mut w)[0].0;
    assert!(matches!(
        w.store.restore_preserved(&id(A), number, &mut Data),
        Err(StoreError::DeletionRequested)
    ));
    w.store.keep_after_damaged_deletion(&id(A)).unwrap();
    w.store
        .restore_preserved(&id(A), number, &mut Data)
        .unwrap();
}

/// Losing the index during an unfinished deletion must not hide what was taken
/// after it.
#[test]
fn a_retried_deletion_with_a_lost_index_keeps_newer_snapshots_listed() {
    for damage in [Some("{"), None] {
        let (mut w, mut hook) = kept_private();
        incomplete(w.store.delete_data(&id(A), &mut hook));
        w.adopt(&a("1.0.0"), &mut hook).unwrap();
        w.store.confirm(&id(A), &mut hook).unwrap();
        w.store.uninstall(&id(A), &mut hook).unwrap();
        let newer: u64 = fs::read_to_string(w.record(A, "sequence.json"))
            .unwrap()
            .parse()
            .unwrap();
        assert!(hook.dir.join(newer.to_string()).exists());
        match damage {
            Some(bytes) => fs::write(w.record(A, "snapshots.json"), bytes).unwrap(),
            None => fs::remove_file(w.record(A, "snapshots.json")).unwrap(),
        }
        let failed = w.store.recover(&mut hook).unwrap().failed;
        assert!(
            matches!(&failed[..], [(_, StoreError::DeletionIncomplete { .. })]),
            "{failed:?}"
        );
        let held = w.store.preserved(&id(A), &mut hook).unwrap();
        assert!(
            held.iter()
                .any(|s| s.number == newer && !s.delete_requested),
            "{held:?}"
        );
    }
}

/// Nothing from before is left, so a damaged record must not come to cover
/// what a new install writes.
#[test]
fn a_new_install_over_nothing_settles_a_damaged_deletion_record() {
    let mut w = uninstalled();
    w.store.delete_data(&id(A), &mut Data).unwrap();
    fs::write(w.record(A, "deletion.json"), "{").unwrap();
    w.install(&a("1.0.0")).unwrap();
    w.store.confirm(&id(A), &mut Data).unwrap();
    w.store.uninstall(&id(A), &mut Data).unwrap();
    let data = w.data(A);
    assert!(data.is_some());
    w.install(&a("1.0.0")).unwrap();
    assert_eq!(w.data(A), data);
    assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
}

/// A snapshot the hook still holds may be one that was to be deleted.
#[test]
fn a_damaged_deletion_record_stays_while_snapshots_are_held() {
    let (mut w, mut hook) = kept_private();
    incomplete(w.store.delete_data(&id(A), &mut hook));
    fs::write(w.record(A, "deletion.json"), "{").unwrap();
    w.adopt(&a("1.0.0"), &mut hook).unwrap();
    unverifiable(&mut w, &mut hook);
}

#[test]
fn data_left_by_a_partial_removal_is_unknown() {
    let mut w = uninstalled();
    let held = w.store.data_dir(&id(A)).join("secret.txt");
    let open =
        std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 1)
            .open(&held)
            .unwrap();
    assert!(data_remains(w.store.delete_data(&id(A), &mut Data)));
    fs::write(w.record(A, "deletion.json"), "{").unwrap();
    w.store.keep_after_damaged_deletion(&id(A)).unwrap();
    drop(open);
    let package = a("1.0.0").package();
    let offer = w.registry.offer(&package);
    let result = w.store.install(
        &offer.release,
        &offer.trust,
        &package.bytes[..],
        now(),
        &mut Data,
    );
    assert!(matches!(result, Err(StoreError::UnknownData)), "{result:?}");
}

#[test]
fn a_deletion_record_from_a_newer_app_is_left_alone() {
    let mut w = uninstalled();
    let newer = r#"{"format":2,"something":"new"}"#;
    fs::write(w.record(A, "deletion.json"), newer).unwrap();
    let refused = |result: Result<(), StoreError>| {
        assert!(
            matches!(result, Err(StoreError::UnsupportedJournal(_))),
            "{result:?}"
        );
    };
    let failed = w.store.recover(&mut Data).unwrap().failed;
    assert!(
        matches!(&failed[..], [(_, StoreError::UnsupportedJournal(_))]),
        "{failed:?}"
    );
    refused(try_adopt(&mut w).map(drop));
    refused(w.store.delete_data(&id(A), &mut Data));
    refused(w.store.keep_after_damaged_deletion(&id(A)));
    refused(w.store.preserved(&id(A), &mut Data).map(drop));
    assert!(secret(&w));
    assert_eq!(
        fs::read_to_string(w.record(A, "deletion.json")).unwrap(),
        newer
    );
}
