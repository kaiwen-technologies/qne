use std::fs;

use serde_json::{Value, json};

use super::{
    failpoints::{self, Action},
    kit::*,
};
use crate::{MAX_CATALOG_BYTES, TrustError, TrustStore};

fn empty(version: u64) -> Value {
    catalog_payload(version, vec![], vec![])
}

fn code(result: Result<(), TrustError>) -> &'static str {
    result.map_or_else(|e| e.code(), |()| "accepted")
}

#[test]
fn a_bad_catalog_never_replaces_the_last_good_one() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    let good = registry.catalog(&empty(5));
    trust.update_catalog(&good, now()).unwrap();
    let state = fs::read(dir.path().join("state.json")).unwrap();

    let mut extra = empty(6);
    extra["surprise"] = json!(1);
    let mut offset = empty(6);
    offset["expiresAt"] = json!("2027-06-01T00:00:00+00:00");
    let mut stale = empty(6);
    stale["expiresAt"] = json!("2026-12-23T00:00:00Z");
    let mut same_version = empty(5);
    same_version["generatedAt"] = json!("2026-12-02T00:00:00Z");
    let payload = serde_json::to_vec(&empty(6)).unwrap();
    let other = serde_json::to_vec(&empty(7)).unwrap();
    let key = &registry.catalog_key;
    let duplicated =
        String::from_utf8(payload.clone())
            .unwrap()
            .replacen('{', "{\"version\":9,", 1);

    let cases = [
        ("threshold", sign(CATALOG, &empty(6), &[&Key::new()])),
        ("threshold", sign(CATALOG, &empty(6), &[&registry.root_key])),
        ("threshold", sign(CATALOG, &empty(6), &[])),
        (
            "threshold",
            envelope(CATALOG, &payload, vec![key.signature(CATALOG, &other)]),
        ),
        (
            "threshold",
            envelope(CATALOG, &payload, vec![key.signature(ROOT, &payload)]),
        ),
        ("payload-type", sign(ROOT, &empty(6), &[key])),
        ("malformed", b"not json".to_vec()),
        ("malformed", registry.catalog(&extra)),
        ("malformed", registry.catalog(&offset)),
        (
            "malformed",
            envelope(
                CATALOG,
                duplicated.as_bytes(),
                vec![key.signature(CATALOG, duplicated.as_bytes())],
            ),
        ),
        ("too-large", vec![b' '; MAX_CATALOG_BYTES + 1]),
        ("rollback", registry.catalog(&empty(4))),
        ("version-reused", registry.catalog(&same_version)),
        ("catalog-expired", registry.catalog(&stale)),
    ];
    for (expected, bytes) in cases {
        assert_eq!(code(trust.update_catalog(&bytes, now())), expected);
        assert_eq!(trust.catalog().unwrap().version, 5);
        assert_eq!(fs::read(dir.path().join("state.json")).unwrap(), state);
    }
    // The same bytes again are fine.
    trust.update_catalog(&good, now()).unwrap();

    drop(trust);
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    assert_eq!(trust.catalog().unwrap().version, 5);
    assert_eq!(
        code(trust.update_catalog(&registry.catalog(&empty(4)), now())),
        "rollback"
    );
    assert!(matches!(
        TrustStore::open(dir.path(), &registry.root()),
        Err(TrustError::Locked)
    ));
}

#[test]
fn a_failed_write_keeps_the_old_metadata() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    trust
        .update_catalog(&registry.catalog(&empty(1)), now())
        .unwrap();
    let next = root_payload(2, (&[&registry.root_key], 1), (&[&registry.catalog_key], 1));
    let next = sign(ROOT, &next, &[&registry.root_key]);

    failpoints::arm("write.before-rename", 1, Action::Fail);
    let result = trust.update_catalog(&registry.catalog(&empty(2)), now());
    assert_eq!(code(result), "io");
    failpoints::arm("write.before-rename", 1, Action::Fail);
    assert_eq!(code(trust.update_root(&next)), "io");
    assert_eq!(
        (trust.root_version(), trust.catalog().unwrap().version),
        (1, 1)
    );
    drop(trust);
    let trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    assert_eq!(
        (trust.root_version(), trust.catalog().unwrap().version),
        (1, 1)
    );
}

#[test]
fn duplicate_signatures_never_add_up() {
    let [root, first, second] = [Key::new(), Key::new(), Key::new()];
    let payload = root_payload(1, (&[&root], 1), (&[&first, &second], 2));
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &sign(ROOT, &payload, &[&root])).unwrap();
    for signers in [&[&first][..], &[&first, &first], &[&first, &root]] {
        let result = trust.update_catalog(&sign(CATALOG, &empty(1), signers), now());
        assert!(
            matches!(
                result,
                Err(TrustError::Threshold {
                    valid: 1,
                    required: 2
                })
            ),
            "{result:?}"
        );
    }
    trust
        .update_catalog(&sign(CATALOG, &empty(1), &[&second, &first]), now())
        .unwrap();
}

#[test]
fn a_malformed_or_undersigned_root_is_refused() {
    let [a, b, c] = [Key::new(), Key::new(), Key::new()];
    let good = root_payload(1, (&[&a, &b], 2), (&[&c], 1));
    let open = |bytes: Vec<u8>| {
        let dir = tempfile::tempdir().unwrap();
        TrustStore::open(dir.path(), &bytes).map(drop)
    };
    open(sign(ROOT, &good, &[&a, &b])).unwrap();
    assert_eq!(code(open(sign(ROOT, &good, &[&a]))), "threshold");
    assert_eq!(code(open(sign(ROOT, &good, &[&a, &a]))), "threshold");

    let edit = |change: &dyn Fn(&mut Value)| {
        let mut payload = good.clone();
        change(&mut payload);
        code(open(sign(ROOT, &payload, &[&a, &b])))
    };
    assert_eq!(
        edit(&|p| p["roles"]["root"]["threshold"] = json!(0)),
        "invalid"
    );
    assert_eq!(
        edit(&|p| p["roles"]["root"]["threshold"] = json!(3)),
        "invalid"
    );
    assert_eq!(
        edit(&|p| p["roles"]["root"]["keyIds"] = json!([a.id(), a.id()])),
        "invalid"
    );
    assert_eq!(
        edit(&|p| p["roles"]["catalog"]["keyIds"] = json!(["ff"])),
        "invalid"
    );
    assert_eq!(edit(&|p| p["version"] = json!(0)), "invalid");
    assert_eq!(edit(&|p| p["schemaVersion"] = json!(2)), "invalid");
    assert_eq!(
        edit(&|p| p["keys"][a.id()]["algorithm"] = json!("rsa")),
        "invalid"
    );
    let text = serde_json::to_string(&good).unwrap();
    let entry = format!("\"{}\":{}", a.id(), good["keys"][a.id()]);
    let twice = text.replacen(&entry, &format!("{entry},{entry}"), 1);
    assert_ne!(twice, text);
    let signatures = [&a, &b].map(|k| k.signature(ROOT, twice.as_bytes()));
    let bytes = envelope(ROOT, twice.as_bytes(), signatures.to_vec());
    assert_eq!(code(open(bytes)), "malformed");
    // A second id for the same key would let one signer count twice.
    assert_eq!(
        edit(&|p| {
            let key = p["keys"][a.id()].clone();
            p["keys"]["0".repeat(64)] = key;
        }),
        "invalid"
    );
}

#[test]
fn root_rotation() {
    let [old_root, old_catalog, new_root, new_catalog] =
        [Key::new(), Key::new(), Key::new(), Key::new()];
    let one = root_payload(1, (&[&old_root], 1), (&[&old_catalog], 1));
    let embedded = sign(ROOT, &one, &[&old_root]);
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &embedded).unwrap();
    trust
        .update_catalog(&sign(CATALOG, &empty(8), &[&old_catalog]), now())
        .unwrap();

    let two = root_payload(2, (&[&new_root], 1), (&[&new_catalog], 1));
    let three = root_payload(3, (&[&new_root], 1), (&[&new_catalog], 1));
    let both = [&old_root, &new_root];
    let cases = [
        ("threshold", sign(ROOT, &two, &[&old_root])),
        ("threshold", sign(ROOT, &two, &[&new_root])),
        ("root-version", sign(ROOT, &three, &both)),
        ("root-version", embedded.clone()),
    ];
    for (expected, bytes) in cases {
        assert_eq!(code(trust.update_root(&bytes)), expected);
        assert_eq!(trust.root_version(), 1);
    }
    assert!(trust.catalog().is_some());

    trust.update_root(&sign(ROOT, &two, &both)).unwrap();
    // The catalog signed by the retired key is gone.
    assert!(trust.catalog().is_none());
    let check = |trust: &mut TrustStore| {
        let old = sign(CATALOG, &empty(9), &[&old_catalog]);
        assert_eq!(code(trust.update_catalog(&old, now())), "threshold");
    };
    check(&mut trust);
    drop(trust);

    // The rotation survives a restart with the old embedded root.
    let mut trust = TrustStore::open(dir.path(), &embedded).unwrap();
    assert_eq!(trust.root_version(), 2);
    assert!(trust.catalog().is_none());
    check(&mut trust);
    trust
        .update_catalog(&sign(CATALOG, &empty(9), &[&new_catalog]), now())
        .unwrap();
    trust
        .update_root(&sign(ROOT, &three, &[&new_root]))
        .unwrap();
    assert_eq!(trust.catalog().unwrap().version, 9);
}

const HUGE: u64 = (1 << 53) - 1;

#[test]
fn replacing_the_catalog_keys_recovers_from_a_stolen_key() {
    let [root, stolen, fresh] = [Key::new(), Key::new(), Key::new()];
    let one = root_payload(1, (&[&root], 1), (&[&stolen], 1));
    let embedded = sign(ROOT, &one, &[&root]);
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &embedded).unwrap();
    let poisoned = sign(CATALOG, &empty(HUGE), &[&stolen]);
    trust.update_catalog(&poisoned, now()).unwrap();

    let two = root_payload(2, (&[&root], 1), (&[&fresh], 1));
    trust.update_root(&sign(ROOT, &two, &[&root])).unwrap();
    assert!(trust.catalog().is_none());
    drop(trust);
    let mut trust = TrustStore::open(dir.path(), &embedded).unwrap();
    assert!(trust.catalog().is_none());
    assert_eq!(code(trust.update_catalog(&poisoned, now())), "threshold");
    trust
        .update_catalog(&sign(CATALOG, &empty(2), &[&fresh]), now())
        .unwrap();
    // The floor is back in force.
    let lower = sign(CATALOG, &empty(1), &[&fresh]);
    assert_eq!(code(trust.update_catalog(&lower, now())), "rollback");
    // The root version has no such reset.
    assert_eq!(
        code(trust.update_root(&sign(ROOT, &two, &[&root]))),
        "root-version"
    );
}

/// The keys and threshold of a role.
type Role<'a> = (&'a [&'a Key], u64);

#[test]
fn the_floor_is_forgotten_only_when_every_catalog_key_is_replaced() {
    let [root, next_root, first, second] = [Key::new(), Key::new(), Key::new(), Key::new()];
    let signed = |payload: &Value| sign(ROOT, payload, &[&root, &next_root]);
    let start = |catalog: Role| signed(&root_payload(1, (&[&root], 1), catalog));
    let base: Role = (&[&first], 1);
    // (new catalog role, floor kept, the old catalog still offered)
    let cases: [(Role, bool, bool); 5] = [
        ((&[&first], 1), true, true),
        ((&[&first, &second], 1), true, true),
        ((&[&first, &second], 2), true, false),
        ((&[&second], 1), false, false),
        ((&[&second, &next_root], 1), false, false),
    ];
    for (role, kept, offered) in cases {
        let next = signed(&root_payload(2, (&[&next_root], 1), role));
        // Through an online rotation, and through an app update that embeds
        // the newer root.
        for online in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let embedded = start(base);
            let mut trust = TrustStore::open(dir.path(), &embedded).unwrap();
            trust
                .update_catalog(&sign(CATALOG, &empty(5), &[&first]), now())
                .unwrap();
            if online {
                trust.update_root(&next).unwrap();
            }
            drop(trust);
            let embedded = if online { &embedded } else { &next };
            let mut trust = TrustStore::open(dir.path(), embedded).unwrap();
            assert_eq!(trust.root_version(), 2);
            assert_eq!(trust.catalog().is_some(), offered, "{online}");
            let lower = sign(CATALOG, &empty(4), role.0);
            let expected = if kept { "rollback" } else { "accepted" };
            assert_eq!(code(trust.update_catalog(&lower, now())), expected);
        }
    }
}

/// Replacing one of two keys keeps the floor, so the other key cannot be used
/// to bring back a catalog from before a revocation.
#[test]
fn a_surviving_key_cannot_replay_an_older_catalog() {
    let [root, kept, stolen, fresh] = [Key::new(), Key::new(), Key::new(), Key::new()];
    let one = root_payload(1, (&[&root], 1), (&[&kept, &stolen], 1));
    let two = root_payload(2, (&[&root], 1), (&[&kept, &fresh], 1));
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &sign(ROOT, &one, &[&root])).unwrap();
    let old = sign(CATALOG, &empty(5), &[&kept]);
    trust.update_catalog(&old, now()).unwrap();
    trust
        .update_catalog(&sign(CATALOG, &empty(6), &[&kept]), now())
        .unwrap();
    trust.update_root(&sign(ROOT, &two, &[&root])).unwrap();
    assert_eq!(code(trust.update_catalog(&old, now())), "rollback");
}

/// What is known to be revoked stays so when the catalog that said it goes.
#[test]
fn revocations_outlive_the_catalog_that_listed_them() {
    let [root, stolen, fresh] = [Key::new(), Key::new(), Key::new()];
    let one = root_payload(1, (&[&root], 1), (&[&stolen], 1));
    let one = sign(ROOT, &one, &[&root]);
    let two = root_payload(2, (&[&root], 1), (&[&fresh], 1));
    let two = sign(ROOT, &two, &[&root]);
    let dir = tempfile::tempdir().unwrap();
    let module = id("official.alpha");
    let version = "1.0.0".parse().unwrap();
    let revoked = |trust: &TrustStore| trust.revocation(&module, &version).is_some();

    let listed = catalog_payload(1, vec![], vec![revocation("official.alpha", "<2.0.0")]);
    let mut trust = TrustStore::open(dir.path(), &one).unwrap();
    trust
        .update_catalog(&sign(CATALOG, &listed, &[&stolen]), now())
        .unwrap();
    // A cached catalog that cannot be read.
    drop(trust);
    let state_path = dir.path().join("state.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    state["catalog"] = json!("unreadable");
    fs::write(&state_path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut trust = TrustStore::open(dir.path(), &one).unwrap();
    assert!(trust.catalog().is_none() && revoked(&trust));
    // A replaced catalog key, online and after a restart.
    trust.update_root(&two).unwrap();
    assert!(revoked(&trust));
    drop(trust);
    let mut trust = TrustStore::open(dir.path(), &one).unwrap();
    assert!(trust.catalog().is_none() && revoked(&trust));
    // Every catalog key was replaced, so the new keys' first catalog decides.
    trust
        .update_catalog(&sign(CATALOG, &empty(1), &[&fresh]), now())
        .unwrap();
    for _restart in 0..2 {
        assert!(!revoked(&trust));
        drop(trust);
        trust = TrustStore::open(dir.path(), &one).unwrap();
    }
}

#[test]
fn only_replacing_every_catalog_key_restarts_the_revocations() {
    let [root, stays, stolen, fresh, last] = std::array::from_fn(|_| Key::new());
    let next = |version, keys: &[&Key]| {
        let payload = root_payload(version, (&[&root], 1), (keys, 1));
        sign(ROOT, &payload, &[&root])
    };
    let one = next(1, &[&stays, &stolen]);
    let two = next(2, &[&stays, &fresh]);
    let three = next(3, &[&last]);
    let listed = vec![revocation("official.alpha", "*")];
    let listed = catalog_payload(1, vec![], listed);
    let module = id("official.alpha");
    let version = "1.0.0".parse().unwrap();
    // The new root arrives over the wire, or inside an app update.
    for embedded in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let revoked = |trust: &TrustStore| {
            let listed = trust.catalog();
            trust.revocation(&module, &version).is_some()
                || listed.is_some_and(|c| c.revocation(&module, &version).is_some())
        };
        let mut trust = TrustStore::open(dir.path(), &one).unwrap();
        trust
            .update_catalog(&sign(CATALOG, &listed, &[&stolen]), now())
            .unwrap();
        trust.update_root(&two).unwrap();
        trust
            .update_catalog(&sign(CATALOG, &empty(2), &[&stays]), now())
            .unwrap();
        assert!(revoked(&trust), "one key stayed");

        let mut anchor = &one;
        if embedded {
            drop(trust);
            anchor = &three;
            trust = TrustStore::open(dir.path(), anchor).unwrap();
        } else {
            trust.update_root(&three).unwrap();
        }
        assert!(revoked(&trust), "kept until a catalog of the new keys");
        drop(trust);
        let mut trust = TrustStore::open(dir.path(), anchor).unwrap();
        assert!(revoked(&trust));
        let clean = sign(CATALOG, &empty(1), &[&last]);
        trust.update_catalog(&clean, now()).unwrap();
        assert!(!revoked(&trust));
        drop(trust);
        assert!(!revoked(&TrustStore::open(dir.path(), anchor).unwrap()));
    }
}

#[test]
fn a_release_stays_revoked_when_a_later_catalog_lists_it_again() {
    let registry = Registry::new();
    let package = Spec::new("official.alpha", "1.0.0").package();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = registry.trust(dir.path(), 1, &[&package]);
    let listing = |version, revocations| {
        let entry = module("official.alpha", "qne-official", vec![package.release()]);
        registry.catalog(&catalog_payload(version, vec![entry], revocations))
    };
    let revoke = vec![revocation("official.alpha", "=1.0.0")];
    trust
        .update_catalog(&listing(2, revoke.clone()), now())
        .unwrap();
    trust.update_catalog(&listing(3, revoke), now()).unwrap();
    trust.update_catalog(&listing(4, vec![]), now()).unwrap();
    let refused = trust.authorize(
        &id("official.alpha"),
        &"1.0.0".parse().unwrap(),
        &environment(),
        now(),
    );
    assert!(matches!(refused, Err(TrustError::Revoked(_))));
    // Listing the same one again did not add to the set.
    assert_eq!(trust.catalog().unwrap().revocations.len(), 1);
}

/// The kept set is bounded, and filling it blocks nothing.
#[test]
fn a_full_set_never_blocks_a_catalog() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    let large = |n: u64| {
        let mut entry = revocation(&format!("official.m{n}"), "*");
        entry["reason"] = json!("x".repeat(MAX_CATALOG_BYTES * 2 / 5));
        entry
    };
    for n in 1..=3 {
        let catalog = catalog_payload(n, vec![], vec![large(n)]);
        trust
            .update_catalog(&registry.catalog(&catalog), now())
            .unwrap();
    }
    let version = "1.0.0".parse().unwrap();
    let revoked = |trust: &TrustStore, n: u64| {
        trust
            .revocation(&id(&format!("official.m{n}")), &version)
            .is_some()
    };
    // The third did not fit, and holds as long as it is listed.
    drop(trust);
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    assert!(revoked(&trust, 1) && revoked(&trust, 2) && revoked(&trust, 3));
    let catalog = catalog_payload(4, vec![], vec![]);
    trust
        .update_catalog(&registry.catalog(&catalog), now())
        .unwrap();
    assert!(revoked(&trust, 1) && revoked(&trust, 2) && !revoked(&trust, 3));
}

const ROTATE: &str = "QNE_ROTATE";

/// The child's side of the test below. Does nothing in a normal run.
#[test]
fn rotating_child() {
    let Ok(request) = std::env::var(ROTATE) else {
        return;
    };
    let (step, dir) = request.split_once('|').unwrap();
    let dir = std::path::Path::new(dir);
    let mut trust = TrustStore::open(dir, &fs::read(dir.join("one")).unwrap()).unwrap();
    failpoints::arm(step, 1, Action::Abort);
    trust
        .update_root(&fs::read(dir.join("two")).unwrap())
        .unwrap();
}

/// The new root and the floor reset are one write: a process killed on either
/// side of it sees both or neither.
#[test]
fn a_crash_during_rotation_keeps_root_and_floor_together() {
    let [root, stolen, fresh] = [Key::new(), Key::new(), Key::new()];
    let one = root_payload(1, (&[&root], 1), (&[&stolen], 1));
    let one = sign(ROOT, &one, &[&root]);
    let two = root_payload(2, (&[&root], 1), (&[&fresh], 1));
    let two = sign(ROOT, &two, &[&root]);
    for (step, rotated) in [("write.before-rename", false), ("trust.saved", true)] {
        let dir = tempfile::tempdir().unwrap();
        let mut trust = TrustStore::open(dir.path(), &one).unwrap();
        trust
            .update_catalog(&sign(CATALOG, &empty(HUGE), &[&stolen]), now())
            .unwrap();
        drop(trust);
        fs::write(dir.path().join("one"), &one).unwrap();
        fs::write(dir.path().join("two"), &two).unwrap();

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::trust::rotating_child", "--nocapture"])
            .env(ROTATE, format!("{step}|{}", dir.path().display()))
            .output()
            .unwrap();
        assert!(!output.status.success(), "{step} was not reached");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));

        let trust = TrustStore::open(dir.path(), &one).unwrap();
        let version = trust.catalog().map(|c| c.version);
        let expected = if rotated { (2, None) } else { (1, Some(HUGE)) };
        assert_eq!((trust.root_version(), version), expected, "{step}");
    }
}

#[test]
fn an_expired_catalog_can_be_read_but_not_installed_from() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let package = Spec::new("official.alpha", "1.0.0").package();
    let trust = registry.trust(dir.path(), 1, &[&package]);
    let module = id("official.alpha");
    let version = "1.0.0".parse().unwrap();
    trust
        .authorize(&module, &version, &environment(), now())
        .unwrap();
    assert!(matches!(
        trust.authorize(&module, &version, &environment(), later()),
        // The root in this fixture expires at the same moment.
        Err(TrustError::RootExpired)
    ));
    assert_eq!(trust.catalog().unwrap().modules.len(), 1);

    let mut short = empty(2);
    short["expiresAt"] = json!("2026-12-25T00:00:00Z");
    let mut trust = trust;
    trust
        .update_catalog(&registry.catalog(&short), now())
        .unwrap();
    assert!(matches!(
        trust.authorize(
            &module,
            &version,
            &environment(),
            now() + std::time::Duration::from_secs(86_400)
        ),
        Err(TrustError::CatalogExpired)
    ));
    assert_eq!(
        code(trust.update_catalog(&registry.catalog(&empty(3)), later())),
        "root-expired"
    );
}

#[test]
fn revoked_prerelease_and_unknown_releases_are_not_authorized() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    let releases = ["1.0.0", "1.1.0", "2.0.0-beta.1"]
        .map(|v| Spec::new("official.alpha", v).package().release());
    let payload = catalog_payload(
        1,
        vec![module("official.alpha", "qne-official", releases.to_vec())],
        vec![revocation("official.alpha", ">=1.1.0, <2.0.0")],
    );
    trust
        .update_catalog(&registry.catalog(&payload), now())
        .unwrap();
    let authorize = |version: &str| {
        trust
            .authorize(
                &id("official.alpha"),
                &version.parse().unwrap(),
                &environment(),
                now(),
            )
            .map_or_else(|e| e.code(), |_| "accepted")
    };
    assert_eq!(authorize("1.0.0"), "accepted");
    assert_eq!(authorize("1.1.0"), "revoked");
    assert_eq!(authorize("2.0.0-beta.1"), "unknown-release");
    assert_eq!(authorize("3.0.0"), "unknown-release");
}

#[test]
fn catalog_rules() {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    let release = Spec::new("official.alpha", "1.0.0").package().release();
    let listed = |releases: Vec<Value>| {
        catalog_payload(
            1,
            vec![module("official.alpha", "qne-official", releases)],
            vec![],
        )
    };
    let mut reject = |payload: Value| {
        let result = trust.update_catalog(&registry.catalog(&payload), now());
        assert!(result.is_err(), "{payload}");
    };
    for (field, value) in [
        ("url", json!("http://example.com/a")),
        ("url", json!("https://user@example.com/a")),
        ("url", json!("https:///a")),
        ("sha256", json!("A".repeat(64))),
        ("manifestSha256", json!("ab")),
        ("sourceRevision", json!("main")),
        ("sdkRange", json!("whenever")),
        ("size", json!(-1)),
        ("extra", json!(true)),
    ] {
        let mut bad = release.clone();
        bad[field] = value;
        reject(listed(vec![bad]));
    }
    let mut rebuilt = release.clone();
    rebuilt["version"] = json!("1.0.0+again");
    reject(listed(vec![release.clone(), rebuilt]));
    let mut twice = listed(vec![release.clone()]);
    let module_entry = twice["modules"][0].clone();
    twice["modules"].as_array_mut().unwrap().push(module_entry);
    reject(twice);
    let mut unknown = listed(vec![release]);
    unknown["modules"][0]["publisher"] = json!("nobody");
    reject(unknown);
    assert!(trust.catalog().is_none());
}
