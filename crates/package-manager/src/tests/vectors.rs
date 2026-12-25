//! The interoperability vectors in `fixtures/trust`, shared with the registry.
//! They hold public keys and signed envelopes only.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::kit::*;
use crate::TrustStore;

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/trust/vectors.json")
}

/// The same key in base64 whose unused last bits are not zero.
fn stray_bits(key: &str) -> String {
    let mut text = key.as_bytes().to_vec();
    // The character before "=" encodes four bits, so the next letter only changes unused ones.
    text[42] = match text[42] {
        b'8' => b'9',
        letter => letter + 1,
    };
    String::from_utf8(text).unwrap()
}

fn outcome(case: &Value) -> String {
    let at = OffsetDateTime::parse(case["now"].as_str().unwrap(), &Rfc3339).unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(at.unix_timestamp() as u64);
    let text = |v: &Value| serde_json::to_vec(v).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut trust = match TrustStore::open(dir.path(), &text(&case["trustedRoot"])) {
        Ok(trust) => trust,
        Err(error) => return error.code().into(),
    };
    let steps = case["steps"].as_array().unwrap();
    for (index, step) in steps.iter().enumerate() {
        let result = match step["kind"].as_str().unwrap() {
            "root" => trust.update_root(&text(&step["envelope"])),
            _ => trust.update_catalog(&text(&step["envelope"]), at),
        };
        if let Err(error) = result {
            assert_eq!(index, steps.len() - 1, "{}: early {error}", case["name"]);
            return error.code().into();
        }
    }
    "accept".into()
}

#[test]
fn vectors_hold() {
    let file: Value = serde_json::from_slice(&fs::read(path()).unwrap()).unwrap();
    let cases = file["cases"].as_array().unwrap();
    assert!(cases.len() >= 42);
    for case in cases {
        assert_eq!(outcome(case), case["expect"], "{}", case["name"]);
    }
}

/// Rewrites the vectors with new keys, which are then forgotten:
/// `cargo test -p qne-package-manager regenerate -- --ignored`
#[test]
#[ignore = "writes fixtures/trust"]
fn regenerate() {
    let [root, catalog, second, new_root, new_catalog] =
        [Key::new(), Key::new(), Key::new(), Key::new(), Key::new()];
    let value = |bytes: Vec<u8>| -> Value { serde_json::from_slice(&bytes).unwrap() };
    let one = root_payload(1, (&[&root], 1), (&[&catalog], 1));
    let pair = root_payload(1, (&[&root], 1), (&[&catalog, &second], 2));
    let two = root_payload(2, (&[&new_root], 1), (&[&new_catalog], 1));
    let same_role = root_payload(2, (&[&new_root], 1), (&[&catalog], 1));
    let partial = root_payload(2, (&[&root], 1), (&[&catalog, &new_catalog], 1));
    let stricter = root_payload(2, (&[&root], 1), (&[&catalog, &second], 2));
    let package = Spec::new("official.alpha", "1.0.0").package();
    let listed = |version| {
        catalog_payload(
            version,
            vec![module(
                "official.alpha",
                "qne-official",
                vec![package.release()],
            )],
            vec![revocation("official.alpha", "<1.0.0")],
        )
    };
    let trusted = value(sign(ROOT, &one, &[&root]));
    let trusted_pair = value(sign(ROOT, &pair, &[&root]));
    let good = |version| json!({"kind": "catalog", "envelope": value(sign(CATALOG, &listed(version), &[&catalog]))});
    let cat = |payload: &Value, keys: &[&Key]| json!({"kind": "catalog", "envelope": value(sign(CATALOG, payload, keys))});
    let rot = |payload: &Value, keys: &[&Key]| json!({"kind": "root", "envelope": value(sign(ROOT, payload, keys))});

    let mut tampered = good(2);
    tampered["envelope"]["payload"] = good(3)["envelope"]["payload"].clone();
    let mut unknown = listed(2);
    unknown["extra"] = json!(1);
    let mut reused = listed(2);
    reused["generatedAt"] = json!("2026-12-02T00:00:00Z");
    let mut stale = listed(2);
    stale["expiresAt"] = json!("2026-12-01T00:00:00Z");
    let mut wrong_type = good(2);
    wrong_type["envelope"]["payloadType"] = json!(ROOT);

    // Signed as asked, but breaking a rule that a JSON schema or another JSON reader may not know.
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut payload = listed(2);
        change(&mut payload);
        vec![cat(&payload, &[&catalog])]
    };
    let release = |change: &dyn Fn(&mut Value)| {
        changed(&|c: &mut Value| change(&mut c["modules"][0]["releases"][0]))
    };
    let twice = |list: &'static str| {
        changed(&move |c: &mut Value| {
            let first = c[list][0].clone();
            c[list].as_array_mut().unwrap().push(first);
        })
    };
    // `payload` with `from` replaced in its text.
    let written = |kind: &str, payload: &Value, key: &Key, from: &str, to: &str| {
        let text = payload.to_string();
        let changed = text.replacen(from, to, 1);
        assert_ne!(text, changed);
        let payload_type = if kind == "root" { ROOT } else { CATALOG };
        let signature = key.signature(payload_type, changed.as_bytes());
        let bytes = envelope(payload_type, changed.as_bytes(), vec![signature]);
        vec![json!({"kind": kind, "envelope": value(bytes)})]
    };
    let next_root = root_payload(2, (&[&root], 1), (&[&catalog], 1));
    let other_root = |change: &dyn Fn(&mut Value)| {
        let mut payload = next_root.clone();
        change(&mut payload);
        vec![rot(&payload, &[&root])]
    };
    // A key that nobody uses is checked as well.
    let extra_key = |raw: [u8; 32]| {
        other_root(&move |r: &mut Value| {
            r["keys"][sha256(&raw)] =
                json!({"algorithm": "ed25519", "publicKey": STANDARD.encode(raw)});
        })
    };
    let mut identity = [0; 32];
    identity[0] = 1;
    let mut off_curve = [0; 32];
    off_curve[0] = 2;
    let mut numeric = good(2);
    let mut signature = numeric["envelope"]["signatures"][0].clone();
    signature["keyid"] = json!(5);
    let signatures = numeric["envelope"]["signatures"].as_array_mut();
    signatures.unwrap().push(signature);

    let case = |name: &str, trusted: &Value, steps: Vec<Value>, expect: &str| {
        json!({"name": name, "now": "2026-12-24T00:00:00Z", "trustedRoot": trusted,
               "steps": steps, "expect": expect})
    };
    let cases = vec![
        case("valid catalog", &trusted, vec![good(2)], "accept"),
        case("higher version", &trusted, vec![good(2), good(3)], "accept"),
        case(
            "identical catalog again",
            &trusted,
            vec![good(2), good(2)],
            "accept",
        ),
        case(
            "older version",
            &trusted,
            vec![good(3), good(2)],
            "rollback",
        ),
        case(
            "same version, other bytes",
            &trusted,
            vec![good(2), cat(&reused, &[&catalog])],
            "version-reused",
        ),
        case(
            "expired catalog",
            &trusted,
            vec![cat(&stale, &[&catalog])],
            "catalog-expired",
        ),
        case("tampered payload", &trusted, vec![tampered], "threshold"),
        case(
            "wrong key",
            &trusted,
            vec![cat(&listed(2), &[&second])],
            "threshold",
        ),
        case(
            "wrong payload type",
            &trusted,
            vec![wrong_type],
            "payload-type",
        ),
        case(
            "unknown field",
            &trusted,
            vec![cat(&unknown, &[&catalog])],
            "malformed",
        ),
        case(
            "threshold met",
            &trusted_pair,
            vec![cat(&listed(2), &[&catalog, &second])],
            "accept",
        ),
        case(
            "threshold not met",
            &trusted_pair,
            vec![cat(&listed(2), &[&catalog])],
            "threshold",
        ),
        case(
            "duplicate signature",
            &trusted_pair,
            vec![cat(&listed(2), &[&catalog, &catalog])],
            "threshold",
        ),
        case(
            "rotation",
            &trusted,
            vec![
                rot(&two, &[&root, &new_root]),
                cat(&listed(2), &[&new_catalog]),
            ],
            "accept",
        ),
        case(
            "rotation without the old key",
            &trusted,
            vec![rot(&two, &[&new_root])],
            "threshold",
        ),
        case(
            "rotation without the new key",
            &trusted,
            vec![rot(&two, &[&root])],
            "threshold",
        ),
        case(
            "retired catalog key",
            &trusted,
            vec![rot(&two, &[&root, &new_root]), good(2)],
            "threshold",
        ),
        case(
            "rotation resets the version floor",
            &trusted,
            vec![
                good(100),
                rot(&two, &[&root, &new_root]),
                cat(&listed(2), &[&new_catalog]),
            ],
            "accept",
        ),
        case(
            "floor holds again after a reset",
            &trusted,
            vec![
                good(100),
                rot(&two, &[&root, &new_root]),
                cat(&listed(3), &[&new_catalog]),
                cat(&listed(2), &[&new_catalog]),
            ],
            "rollback",
        ),
        case(
            "unchanged catalog role keeps the floor",
            &trusted,
            vec![good(3), rot(&same_role, &[&root, &new_root]), good(2)],
            "rollback",
        ),
        case(
            "threshold change keeps the floor",
            &trusted,
            vec![
                good(3),
                rot(&stricter, &[&root]),
                cat(&listed(2), &[&catalog, &second]),
            ],
            "rollback",
        ),
        case(
            "one surviving catalog key keeps the floor",
            &trusted,
            vec![
                good(3),
                rot(&partial, &[&root]),
                cat(&listed(2), &[&new_catalog]),
            ],
            "rollback",
        ),
        case(
            "replayed root",
            &trusted,
            vec![rot(&one, &[&root])],
            "root-version",
        ),
        case(
            "a space is no comma in a range",
            &trusted,
            release(&|r| r["sdkRange"] = json!(">=0.1.0 <2.0.0")),
            "malformed",
        ),
        case(
            "alternatives are not a range",
            &trusted,
            release(&|r| r["coreRange"] = json!("1 || 2")),
            "malformed",
        ),
        case(
            "unreadable revocation",
            &trusted,
            changed(&|c| c["revocations"][0]["versions"] = json!("all")),
            "malformed",
        ),
        case(
            "duplicate publisher",
            &trusted,
            twice("publishers"),
            "invalid",
        ),
        case("duplicate module", &trusted, twice("modules"), "invalid"),
        case(
            "duplicate release",
            &trusted,
            changed(&|c| {
                let releases = c["modules"][0]["releases"].as_array_mut().unwrap();
                releases.push(releases[0].clone());
            }),
            "invalid",
        ),
        case(
            "unknown publisher",
            &trusted,
            changed(&|c| c["modules"][0]["publisher"] = json!("ghost")),
            "invalid",
        ),
        case(
            "catalog expires on a day that does not exist",
            &trusted,
            changed(&|c| c["expiresAt"] = json!("2098-02-30T00:00:00Z")),
            "malformed",
        ),
        case(
            "release of a day that does not exist",
            &trusted,
            release(&|r| r["publishedAt"] = json!("2026-02-30T00:00:00Z")),
            "malformed",
        ),
        case(
            "catalog version written as 2.0",
            &trusted,
            written(
                "catalog",
                &listed(2),
                &catalog,
                "\"version\":2",
                "\"version\":2.0",
            ),
            "malformed",
        ),
        case(
            "half a character",
            &trusted,
            written(
                "catalog",
                &listed(2),
                &catalog,
                "\"displayName\":\"",
                "\"displayName\":\"\\ud800",
            ),
            "malformed",
        ),
        case(
            "numeric keyid of another signature",
            &trusted,
            vec![numeric],
            "malformed",
        ),
        case(
            "next root",
            &trusted,
            vec![rot(&next_root, &[&root])],
            "accept",
        ),
        case(
            "threshold written as 1.0",
            &trusted,
            written(
                "root",
                &next_root,
                &root,
                "\"threshold\":1",
                "\"threshold\":1.0",
            ),
            "malformed",
        ),
        case(
            "root expires on a day that does not exist",
            &trusted,
            other_root(&|r| r["expiresAt"] = json!("2098-02-30T00:00:00Z")),
            "malformed",
        ),
        case(
            "identity as a public key",
            &trusted,
            extra_key(identity),
            "invalid",
        ),
        case(
            "public key that is not on the curve",
            &trusted,
            extra_key(off_curve),
            "invalid",
        ),
        case(
            "public key with stray bits in its base64",
            &trusted,
            other_root(&|r| {
                let key = &mut r["keys"][catalog.id()]["publicKey"];
                *key = json!(stray_bits(key.as_str().unwrap()));
            }),
            "invalid",
        ),
        case(
            "threshold above the number of keys",
            &trusted,
            other_root(&|r| r["roles"]["catalog"]["threshold"] = json!(2)),
            "invalid",
        ),
    ];
    let file = json!({
        "description": "Trust vectors (ADR-0003). Start from trustedRoot, apply steps in order at time now. Every step but the last is accepted; expect is the result of the last. The accepted version is forgotten only when a new root leaves no key of the previous catalog role. No private keys: they were discarded.",
        "cases": cases,
    });
    fs::create_dir_all(path().parent().unwrap()).unwrap();
    let mut text = serde_json::to_string_pretty(&file).unwrap();
    text.push('\n');
    fs::write(path(), text).unwrap();
}
