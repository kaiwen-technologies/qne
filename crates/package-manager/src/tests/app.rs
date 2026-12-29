use std::fs;

use serde_json::{Value, json};

use super::kit::*;
use crate::{AppTrust, MAX_APP_BYTES, TrustError};

const APP: &str = "application/vnd.qne.app.v1+json";

struct Signer {
    root: Key,
    key: Key,
}

impl Signer {
    fn new() -> Self {
        Self {
            root: Key::new(),
            key: Key::new(),
        }
    }

    fn root(&self, version: u64) -> Vec<u8> {
        let payload = root_payload(version, (&[&self.root], 1), (&[&self.key], 1));
        sign(ROOT, &payload, &[&self.root])
    }

    fn app(&self, payload: &Value) -> Vec<u8> {
        sign(APP, payload, &[&self.key])
    }
}

fn payload(version: u64, qne: &str) -> Value {
    json!({
        "schemaVersion": 1,
        "version": version,
        "expiresAt": EXPIRES,
        "release": {
            "version": qne,
            "sha256": "a".repeat(64),
            "size": 1000,
            "url": "https://downloads.example.invalid/setup.exe",
            "notes": { "en": "New", "tr": "Yeni" },
        },
    })
}

fn code(result: Result<(), TrustError>) -> &'static str {
    result.map_or_else(|e| e.code(), |()| "accepted")
}

fn offered(trust: &AppTrust, installed: &str) -> Option<String> {
    let release = trust.offer(&installed.parse().unwrap(), now());
    release.map(|release| release.version.to_string())
}

#[test]
fn only_a_newer_version_is_offered_and_only_while_it_is_fresh() {
    let signer = Signer::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = AppTrust::open(dir.path(), &signer.root(1)).unwrap();
    assert_eq!(offered(&trust, "0.0.0"), None);
    let signed = signer.app(&payload(1, "1.2.0"));
    trust.update(&signed, now()).unwrap();
    for (installed, expected) in [
        ("1.1.9", Some("1.2.0".to_owned())),
        ("1.2.0", None),
        ("1.10.0", None),
    ] {
        assert_eq!(offered(&trust, installed), expected, "{installed}");
    }
    assert!(trust.offer(&"1.0.0".parse().unwrap(), later()).is_none());

    // It is still there after a restart.
    drop(trust);
    let trust = AppTrust::open(dir.path(), &signer.root(1)).unwrap();
    assert_eq!(offered(&trust, "1.0.0").as_deref(), Some("1.2.0"));
}

#[test]
fn nothing_that_breaks_a_rule_replaces_what_was_accepted() {
    let signer = Signer::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = AppTrust::open(dir.path(), &signer.root(1)).unwrap();
    trust
        .update(&signer.app(&payload(5, "1.2.0")), now())
        .unwrap();
    let state = fs::read(dir.path().join("state.json")).unwrap();

    let with = |pointer: &str, value: Value| {
        let mut changed = payload(6, "1.3.0");
        *changed.pointer_mut(pointer).unwrap() = value;
        signer.app(&changed)
    };
    let mut extra = payload(6, "1.3.0");
    extra["release"]["downgrade"] = json!(true);
    let next = payload(6, "1.3.0");
    let cases = [
        ("threshold", sign(APP, &next, &[&Key::new()])),
        // The root key signs roots only.
        ("threshold", sign(APP, &next, &[&signer.root])),
        // A module list, although the right key signed it.
        ("payload-type", sign(CATALOG, &next, &[&signer.key])),
        ("malformed", signer.app(&extra)),
        ("malformed", with("/release/version", json!("1"))),
        ("invalid", with("/release/version", json!("1.3.0-beta.1"))),
        ("invalid", with("/release/version", json!("1.3.0+a"))),
        ("invalid", with("/release/sha256", json!("A".repeat(64)))),
        ("invalid", with("/release/size", json!(0))),
        ("invalid", with("/release/size", json!(1_000_000_000))),
        ("invalid", with("/release/url", json!("http://a.example/"))),
        ("invalid", with("/schemaVersion", json!(2))),
        (
            "catalog-expired",
            with("/expiresAt", json!("2026-12-23T00:00:00Z")),
        ),
        ("rollback", signer.app(&payload(4, "9.0.0"))),
        ("version-reused", signer.app(&payload(5, "9.0.0"))),
        ("too-large", vec![b' '; MAX_APP_BYTES + 1]),
    ];
    for (index, (expected, bytes)) in cases.into_iter().enumerate() {
        assert_eq!(code(trust.update(&bytes, now())), expected, "case {index}");
        assert_eq!(offered(&trust, "1.0.0").as_deref(), Some("1.2.0"));
        assert_eq!(fs::read(dir.path().join("state.json")).unwrap(), state);
    }
    // Also after a restart.
    drop(trust);
    let mut trust = AppTrust::open(dir.path(), &signer.root(1)).unwrap();
    let older = signer.app(&payload(4, "9.0.0"));
    assert_eq!(code(trust.update(&older, now())), "rollback");
    let result = trust.update(&signer.app(&next), later());
    assert_eq!(code(result), "root-expired");
}

#[test]
fn a_stolen_key_is_replaced_by_the_next_root() {
    let old = Signer::new();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = AppTrust::open(dir.path(), &old.root(1)).unwrap();
    let stolen = old.app(&payload(1_000_000, "99.0.0"));
    trust.update(&stolen, now()).unwrap();

    let new = Signer {
        root: old.root,
        key: Key::new(),
    };
    let stranger = Signer::new();
    assert_eq!(code(trust.update_root(&stranger.root(2))), "threshold");
    assert_eq!(code(trust.update_root(&new.root(3))), "root-version");
    trust.update_root(&new.root(2)).unwrap();
    assert_eq!(offered(&trust, "1.0.0"), None);
    assert_eq!(code(trust.update(&stolen, now())), "threshold");
    // The high number of the thief does not stand in the way.
    trust.update(&new.app(&payload(2, "1.1.0")), now()).unwrap();
    drop(trust);
    // The root that is built in is older than the stored one.
    let trust = AppTrust::open(dir.path(), &new.root(1)).unwrap();
    assert_eq!(trust.root_version(), 2);
    assert_eq!(offered(&trust, "1.0.0").as_deref(), Some("1.1.0"));
}

#[test]
fn a_damaged_state_does_not_stop_updates() {
    let signer = Signer::new();
    let dir = tempfile::tempdir().unwrap();
    for damaged in ["", "{}", r#"{"root":"x","app":null,"floor":null}"#] {
        fs::write(dir.path().join("state.json"), damaged).unwrap();
        let mut trust = AppTrust::open(dir.path(), &signer.root(1)).unwrap();
        assert_eq!(offered(&trust, "1.0.0"), None);
        trust
            .update(&signer.app(&payload(1, "1.2.0")), now())
            .unwrap();
    }
    assert!(AppTrust::open(dir.path(), b"{}").is_err());
}
