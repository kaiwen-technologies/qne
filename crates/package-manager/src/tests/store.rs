use std::{fs, path::Path};

use serde_json::json;

use super::{
    failpoints::{self, Action},
    kit::*,
};
use crate::{Installed, Limits, PackageStore, StoreError};

struct World {
    registry: Registry,
    dir: tempfile::TempDir,
    store: PackageStore,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = PackageStore::open(dir.path(), Limits::default()).unwrap();
        Self {
            registry: Registry::new(),
            dir,
            store,
        }
    }

    fn install(&mut self, spec: &Spec) -> Result<Installed, StoreError> {
        let package = spec.package();
        let offer = self.registry.offer(&package);
        self.store.install(
            &offer.release,
            &offer.trust,
            &package.bytes[..],
            now(),
            &mut Data,
        )
    }

    fn rollback(&mut self, module: &str) -> Result<(), StoreError> {
        let package = Spec::new("community.unrelated", "1.0.0").package();
        let offer = self.registry.offer(&package);
        self.store.rollback(&id(module), &offer.trust, &mut Data)
    }

    fn add(&mut self, spec: &Spec) {
        self.install(spec).unwrap();
        self.store.confirm(&id(spec.module()), &mut Data).unwrap();
    }

    fn data(&self, module: &str) -> String {
        fs::read_to_string(self.store.data_dir(&id(module)).join(STATE)).unwrap_or_default()
    }

    fn version(&self, module: &str) -> Option<String> {
        self.store
            .active(&id(module))
            .unwrap()
            .map(|a| a.current.version.to_string())
    }
}

const A: &str = "official.alpha";
const B: &str = "official.beta";

fn a(version: &str) -> Spec {
    Spec::new(A, version)
}

fn page(world: &World, module: &str) -> String {
    let active = world.store.active(&id(module)).unwrap().unwrap();
    let dir = world.store.package_dir(&id(module), &active.current);
    fs::read_to_string(dir.join("ui/index.html")).unwrap()
}

#[test]
fn install_update_confirm_rollback_uninstall() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    assert_eq!(w.data(A), "1.0.0 1");
    let first = w.store.active(&id(A)).unwrap().unwrap().current;

    w.install(&a("1.1.0").with("dataSchemaVersion", json!(2)))
        .unwrap();
    let pending = w.store.active(&id(A)).unwrap().unwrap();
    assert!(!pending.confirmed);
    assert!(w.store.package_dir(&id(A), &first).exists());
    assert!(matches!(
        w.install(&a("1.2.0")),
        Err(StoreError::Unconfirmed)
    ));
    assert!(matches!(
        w.store.uninstall(&id(A), &mut Data),
        Err(StoreError::Unconfirmed)
    ));

    w.rollback(A).unwrap();
    assert_eq!(w.version(A).as_deref(), Some("1.0.0"));
    assert_eq!(w.data(A), "1.0.0 1");
    assert!(page(&w, A).contains("1.0.0"));
    assert!(!w.store.package_dir(&id(A), &pending.current).exists());

    w.add(&a("1.1.0"));
    assert!(!w.store.package_dir(&id(A), &first).exists());
    assert!(snapshots(&w.store.data_dir(&id(A))).is_empty());
    assert!(matches!(w.rollback(A), Err(StoreError::NothingPending)));
    assert!(matches!(
        w.store.delete_data(&id(A), &mut Data),
        Err(StoreError::StillInstalled)
    ));

    w.store.uninstall(&id(A), &mut Data).unwrap();
    assert_eq!(w.version(A), None);
    assert_eq!(w.data(A), "1.1.0 1");
    w.store.delete_data(&id(A), &mut Data).unwrap();
    assert!(!w.store.data_dir(&id(A)).exists());
}

#[test]
fn rolling_back_a_first_install_removes_it() {
    let mut w = World::new();
    w.install(&a("1.0.0")).unwrap();
    w.rollback(A).unwrap();
    assert_eq!(w.version(A), None);
    assert_eq!(w.data(A), "");
}

#[test]
fn a_reinstall_migrates_from_the_retained_version() {
    struct Spy(Vec<crate::DataVersion>);
    impl crate::Migration for Spy {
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
            self.0.push(step.from.clone());
            Ok(())
        }
        fn restore(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
            Ok(())
        }
        fn discard(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.store.uninstall(&id(A), &mut Data).unwrap();
    let package = a("1.0.0").package();
    let offer = w.registry.offer(&package);
    let mut spy = Spy(vec![]);
    w.store
        .install(
            &offer.release,
            &offer.trust,
            &package.bytes[..],
            now(),
            &mut spy,
        )
        .unwrap();
    let known = crate::DataVersion::Known {
        version: "1.0.0".parse().unwrap(),
        schema: 1,
    };
    assert_eq!(spy.0, [known]);
}

#[test]
fn package_must_match_the_catalog() {
    let mut w = World::new();
    let package = a("1.0.0").package();
    let offer = w.registry.offer(&package);
    let mut altered = package.bytes.clone();
    altered[40] ^= 1;
    let mut longer = package.bytes.clone();
    longer.push(0);
    for bytes in [&altered[..], &longer, &package.bytes[1..], &[]] {
        assert!(matches!(
            w.store
                .install(&offer.release, &offer.trust, bytes, now(), &mut Data),
            Err(StoreError::Digest)
        ));
    }
    assert!(matches!(
        w.store.install(
            &offer.release,
            &offer.trust,
            &package.bytes[..],
            later(),
            &mut Data
        ),
        Err(StoreError::Trust(crate::TrustError::RootExpired))
    ));
    assert_eq!(w.version(A), None);
    assert_eq!(w.data(A), "");

    // The catalog's claims about the manifest are checked one by one.
    let cases = [
        ("manifestSha256", json!("0".repeat(64)), None),
        ("version", json!("1.0.1"), Some("version")),
        ("sdkRange", json!(">=0.1.0"), Some("sdkRange")),
        ("coreRange", json!(">=0.1.0"), Some("coreRange")),
        (
            "permissions",
            json!([{"capability": "clipboard.read", "reasonKey": "r"}]),
            Some("permissions"),
        ),
    ];
    for (field, value, mismatch) in cases {
        let mut release = package.release();
        release[field] = value;
        let result = install_listed(&mut w, A, "qne-official", release, &package);
        match (mismatch, result) {
            (None, Some(Err(StoreError::ManifestDigest))) => {}
            (Some(expected), Some(Err(StoreError::Mismatch(found)))) if expected == found => {}
            (_, other) => panic!("{field}: {other:?}"),
        }
    }
    for (listed_id, publisher, field) in [
        ("official.other", "qne-official", "id"),
        (A, "someone", "publisher"),
    ] {
        let result = install_listed(&mut w, listed_id, publisher, package.release(), &package);
        match result {
            Some(Err(StoreError::Mismatch(found))) => assert_eq!(found, field),
            other => panic!("{field}: {other:?}"),
        }
    }
}

/// Installs `package` as authorized by a catalog entry that may lie about it.
fn install_listed(
    w: &mut World,
    module_id: &str,
    publisher: &str,
    release: serde_json::Value,
    package: &Package,
) -> Option<Result<Installed, StoreError>> {
    let dir = tempfile::tempdir().unwrap();
    let mut trust = crate::TrustStore::open(dir.path(), &w.registry.root()).unwrap();
    let version = release["version"].as_str().unwrap().parse().unwrap();
    let catalog = catalog_payload(1, vec![module(module_id, publisher, vec![release])], vec![]);
    trust
        .update_catalog(&w.registry.catalog(&catalog), now())
        .unwrap();
    let authorized = trust
        .authorize(&id(module_id), &version, &environment(), now())
        .ok()?;
    Some(
        w.store
            .install(&authorized, &trust, &package.bytes[..], now(), &mut Data),
    )
}

#[test]
fn official_namespace_and_trusted_runtime_need_an_official_publisher() {
    let mut w = World::new();
    let by_someone = |module: &str| Spec::new(module, "1.0.0").with("publisher", json!("someone"));
    let trusted = json!({"tier": "trusted", "entrypoint": "ui/index.html"});
    for spec in [
        by_someone("official.fake"),
        by_someone("community.sneaky").with("runtime", trusted.clone()),
    ] {
        assert!(matches!(w.install(&spec), Err(StoreError::NotOfficial)));
        assert_eq!(w.version(spec.module()), None);
    }
    w.add(&by_someone("community.fine"));
    w.add(&a("1.0.0").with("runtime", trusted));
}

#[test]
fn a_bad_manifest_or_archive_leaves_the_old_version() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    assert!(matches!(
        w.install(&a("2.0.0").with("surprise", json!(1))),
        Err(StoreError::Manifest(_))
    ));
    let mut package = a("2.0.0").package();
    package.bytes = zip(&[Entry::new("../x", b"x")]);
    let offer = w.registry.offer(&package);
    assert!(matches!(
        w.store.install(
            &offer.release,
            &offer.trust,
            &package.bytes[..],
            now(),
            &mut Data
        ),
        Err(StoreError::Archive(_))
    ));
    assert_eq!(w.version(A).as_deref(), Some("1.0.0"));
    assert_eq!(w.data(A), "1.0.0 1");
}

#[test]
fn versions_data_and_publisher_cannot_go_backwards() {
    let mut w = World::new();
    let v2 = a("2.0.0").with("dataSchemaVersion", json!(2));
    w.add(&v2);
    for version in ["1.0.0", "2.0.0"] {
        assert!(matches!(
            w.install(&a(version)),
            Err(StoreError::NotNewer { .. })
        ));
    }
    assert!(matches!(
        w.install(&a("3.0.0")),
        Err(StoreError::DataSchemaDowngrade {
            data: 2,
            package: 1
        })
    ));
    w.store.uninstall(&id(A), &mut Data).unwrap();
    // Retained data still binds a reinstall.
    assert!(matches!(
        w.install(&a("1.0.0")),
        Err(StoreError::DataSchemaDowngrade { .. })
    ));
    let taken_over = Spec::new("community.tool", "1.0.0");
    w.add(&taken_over);
    w.store.uninstall(&id("community.tool"), &mut Data).unwrap();
    assert!(matches!(
        w.install(&taken_over.with("publisher", json!("someone"))),
        Err(StoreError::PublisherChanged(_))
    ));
    w.add(&v2);
}

#[test]
fn dependencies_are_enforced() {
    let mut w = World::new();
    let needs = |on: &str, range: &str| json!({ on: range });
    let beta = Spec::new(B, "1.0.0").with("dependencies", needs(A, "^1.0"));
    assert!(matches!(
        w.install(&beta),
        Err(StoreError::MissingDependency(..))
    ));
    w.add(&a("1.0.0"));
    w.add(&beta);
    assert!(matches!(
        w.store.uninstall(&id(A), &mut Data),
        Err(StoreError::RequiredBy(_))
    ));
    assert!(matches!(
        w.install(&a("2.0.0")),
        Err(StoreError::RequiredBy(_))
    ));
    assert!(matches!(
        w.install(&a("1.5.0").with("dependencies", needs(B, "^1.0"))),
        Err(StoreError::Cycle(_))
    ));
}

#[test]
fn one_process_and_usable_ids_only() {
    let mut w = World::new();
    assert!(matches!(
        PackageStore::open(w.dir.path(), Limits::default()),
        Err(StoreError::Locked)
    ));
    assert!(matches!(
        w.store.active(&id("con.tool")),
        Err(StoreError::UnusableId(_))
    ));
    assert!(matches!(
        w.store.uninstall(&id(A), &mut Data),
        Err(StoreError::NotInstalled)
    ));
}

/// A real write failure, not an injected one.
#[test]
fn a_write_that_fails_keeps_the_old_version() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    // The temporary file for `active.json` cannot be created over a folder.
    let blocker = w.dir.path().join("modules").join(A).join("active.tmp");
    fs::create_dir(&blocker).unwrap();
    assert!(matches!(w.install(&a("2.0.0")), Err(StoreError::Io(_))));
    assert_eq!(w.version(A).as_deref(), Some("1.0.0"));
    assert_eq!(w.data(A), "1.0.0 1");
    fs::remove_dir(&blocker).unwrap();
    w.add(&a("2.0.0"));
}

/// Disk full at every step of an update: the old version survives everything
/// before the commit point, and the caller learns which one is active.
#[test]
fn disk_full_at_any_install_step() {
    let steps = [
        ("write.before-rename", 3),
        ("install.staging", 1),
        ("install.copied", 1),
        ("install.extracting", 2),
        ("install.verified", 1),
        ("install.moved", 1),
        ("hook.mid-migrate", 1),
        ("install.migrated", 1),
        ("install.activated", 1),
        ("install.cleaned", 1),
    ];
    for (step, times) in steps {
        for nth in 1..=times {
            let mut w = World::new();
            w.add(&a("1.0.0"));
            let package = a("2.0.0").package();
            let offer = w.registry.offer(&package);
            failpoints::arm(step, nth, Action::Fail);
            let result = w.store.install(
                &offer.release,
                &offer.trust,
                &package.bytes[..],
                now(),
                &mut Data,
            );
            assert!(!failpoints::disarm(), "{step} {nth} was not reached");
            // Past the commit point, but the tidying up is still owed.
            if step == "install.cleaned" {
                assert!(matches!(
                    w.store.active(&id(A)),
                    Err(StoreError::RecoveryRequired(_))
                ));
                assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
            }
            let committed = matches!(step, "install.activated" | "install.cleaned");
            assert_eq!(result.is_ok(), step == "install.activated", "{step} {nth}");
            let expected = if committed { "2.0.0" } else { "1.0.0" };
            assert_eq!(w.version(A).as_deref(), Some(expected), "{step} {nth}");
            assert_eq!(w.data(A), format!("{expected} 1"), "{step} {nth}");
            assert!(page(&w, A).contains(expected));
        }
    }
}

#[test]
fn a_failing_hook_blocks_only_its_module() {
    let mut w = World::new();
    w.add(&Spec::new(B, "1.0.0"));
    w.add(&a("1.0.0"));
    w.install(&a("2.0.0")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let trust = w.registry.trust(dir.path(), 1, &[]);
    let mut stuck = Broken {
        restore: true,
        ..Broken::default()
    };
    assert!(w.store.rollback(&id(A), &trust, &mut stuck).is_err());
    assert!(matches!(
        w.store.active(&id(A)),
        Err(StoreError::RecoveryRequired(_))
    ));
    assert_eq!(w.store.recover(&mut stuck).unwrap().failed.len(), 1);
    assert_eq!(w.version(B).as_deref(), Some("1.0.0"));
    assert!(w.store.recover(&mut Data).unwrap().failed.is_empty());
    assert_eq!(w.version(A).as_deref(), Some("1.0.0"));
}

#[test]
fn damaged_records_are_errors() {
    let mut w = World::new();
    w.add(&a("1.0.0"));
    let record: &Path = &w.dir.path().join("modules").join(A).join("active.json");
    fs::write(record, "{").unwrap();
    assert!(matches!(
        w.store.active(&id(A)),
        Err(StoreError::Corrupted(_))
    ));
}

/// Keeps its data and snapshots in memory, as a database would.
#[derive(Default)]
struct Database {
    data: bool,
    stuck: bool,
}

impl crate::Migration for Database {
    fn holds_data(&mut self, _: &qne_core::ModuleId) -> std::io::Result<bool> {
        Ok(self.data)
    }
    fn erase(&mut self, _: &qne_core::ModuleId) -> std::io::Result<()> {
        if self.stuck {
            return Err(std::io::Error::other("busy"));
        }
        self.data = false;
        Ok(())
    }
    fn list(&mut self, _: &qne_core::ModuleId, _: &Path) -> std::io::Result<Vec<u64>> {
        Ok(Vec::new())
    }
    fn preserve(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
        Ok(())
    }
    fn migrate(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
        Ok(())
    }
    fn restore(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
        Ok(())
    }
    fn discard(&mut self, _: &crate::MigrationStep) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn deleting_is_complete_only_when_data_outside_the_folder_is_gone() {
    let mut w = World::new();
    let package = Spec::new("community.one", "1.0.0").package();
    let module = id("community.one");
    let offer = w.registry.offer(&package);
    let mut hook = Database::default();
    let install = |store: &mut PackageStore, hook: &mut Database| {
        let (release, trust) = (&offer.release, &offer.trust);
        store.install(release, trust, &package.bytes[..], now(), hook)
    };
    install(&mut w.store, &mut hook).unwrap();
    w.store.confirm(&module, &mut hook).unwrap();
    w.store.uninstall(&module, &mut hook).unwrap();

    hook = Database {
        data: true,
        stuck: true,
    };
    let left = w.store.delete_data(&module, &mut hook);
    assert!(matches!(
        left,
        Err(StoreError::DeletionIncomplete {
            data_remains: true,
            ..
        })
    ));
    assert!(install(&mut w.store, &mut hook).is_err());

    // The request goes on by itself.
    hook.stuck = false;
    assert!(w.store.recover(&mut hook).unwrap().failed.is_empty());
    assert!(!hook.data);
    install(&mut w.store, &mut hook).unwrap();
    w.store.confirm(&module, &mut hook).unwrap();
    w.store.uninstall(&module, &mut hook).unwrap();

    // Nobody knows whether the data was to be deleted, so nobody gets it.
    let record = w.dir.path().join("modules/community.one/deletion.json");
    fs::write(record, "damaged").unwrap();
    hook.data = true;
    let refused = install(&mut w.store, &mut hook);
    assert!(matches!(refused, Err(StoreError::DeletionUnverifiable(_))));
    assert!(hook.data);
}

#[test]
fn restored_data_belongs_to_the_version_that_the_backup_names() {
    let known = |publisher: &str, version: &str, schema| crate::DataState {
        publisher: Some(publisher.to_owned()),
        version: crate::DataVersion::Known {
            version: version.parse().unwrap(),
            schema,
        },
    };
    let mut w = World::new();
    w.add(&a("1.1.0"));
    w.add(&Spec::new(B, "1.0.0"));
    w.store.uninstall(&id(B), &mut Data).unwrap();
    let states = w.store.data_states().unwrap();
    assert_eq!(states[&id(A)], known("qne-official", "1.1.0", 1));
    assert_eq!(states[&id(B)], known("qne-official", "1.0.0", 1));

    let of = |state: crate::DataState| [(id(A), state)].into();
    let check = |w: &World, state| w.store.check_restored(&of(state), true);
    check(&w, known("qne-official", "1.0.0", 1)).unwrap();
    assert!(matches!(
        check(&w, known("qne-official", "2.0.0", 2)),
        Err(StoreError::DataSchemaDowngrade {
            data: 2,
            package: 1
        })
    ));
    assert!(matches!(
        check(&w, known("someone", "1.0.0", 1)),
        Err(StoreError::PublisherChanged(_))
    ));
    let unknown = crate::DataState {
        publisher: None,
        version: crate::DataVersion::Unknown,
    };
    assert!(matches!(check(&w, unknown), Err(StoreError::UnknownData)));
    w.install(&a("1.2.0")).unwrap();
    assert!(matches!(
        check(&w, known("qne-official", "1.0.0", 1)),
        Err(StoreError::Unconfirmed)
    ));
    w.store.confirm(&id(A), &mut Data).unwrap();

    // The backup has no data of B, but some of a module that was never here.
    const C: &str = "official.gamma";
    let restored = [
        (id(A), known("qne-official", "1.0.0", 1)),
        (id(C), known("qne-official", "3.0.0", 3)),
    ]
    .into();
    for _ in 0..2 {
        w.store.adopt_restored(&restored).unwrap();
        let states = w.store.data_states().unwrap();
        assert_eq!(states[&id(A)], known("qne-official", "1.2.0", 1));
        assert_eq!(states[&id(B)], crate::DataState::default());
        assert_eq!(states[&id(C)], known("qne-official", "3.0.0", 3));
    }
    assert!(matches!(
        w.install(&Spec::new(C, "3.0.0")),
        Err(StoreError::DataSchemaDowngrade {
            data: 3,
            package: 1
        })
    ));
    w.install(&Spec::new(C, "3.0.0").with("dataSchemaVersion", json!(3)))
        .unwrap();
}

#[test]
fn a_restore_settles_what_the_lost_data_left_open() {
    let known = |version: &str, schema| crate::DataState {
        publisher: Some("qne-official".into()),
        version: crate::DataVersion::Known {
            version: version.parse().unwrap(),
            schema,
        },
    };
    let mut w = World::new();
    w.add(&a("1.0.0"));
    w.install(&a("1.1.0")).unwrap();
    w.add(&Spec::new(B, "1.0.0").with("dataSchemaVersion", json!(2)));
    // The process ended in the middle of removing it, and with the data unreadable it stays there.
    let journal = w.dir.path().join("modules").join(B).join("journal.json");
    fs::write(&journal, r#"{"format":1,"operation":"uninstall"}"#).unwrap();
    let interrupted = w.store.active(&id(B));
    assert!(
        matches!(interrupted, Err(StoreError::RecoveryRequired(_))),
        "{interrupted:?}"
    );

    let restored = [(id(A), known("1.0.0", 1)), (id(B), known("1.0.0", 2))].into();
    assert!(matches!(
        w.store.check_restored(&restored, true),
        Err(StoreError::Unconfirmed)
    ));
    w.store.check_restored(&restored, false).unwrap();
    for _ in 0..2 {
        w.store.adopt_restored(&restored).unwrap();
        let active = w.store.active(&id(A)).unwrap().unwrap();
        assert!(active.confirmed && active.previous.is_none());
        assert!(w.store.package_dir(&id(A), &active.current).exists());
        assert!(matches!(w.rollback(A), Err(StoreError::NothingPending)));
        assert!(!journal.exists());
        assert_eq!(w.store.data_states().unwrap()[&id(B)], known("1.0.0", 2));
    }
    // Installing it again is all that is left to do, and not with a version that is too old.
    assert!(matches!(
        w.install(&Spec::new(B, "1.0.0")),
        Err(StoreError::DataSchemaDowngrade { .. })
    ));
    w.add(&Spec::new(B, "1.0.0").with("dataSchemaVersion", json!(2)));
}
