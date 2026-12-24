//! Runs the shared conformance fixtures against both the JSON Schema and the
//! Rust rules, so the two descriptions of the contract cannot drift apart.

#![allow(clippy::unwrap_used)]

use std::{fs, path::PathBuf};

use qne_core::manifest::Manifest;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures(kind: &str) -> Vec<(String, Vec<u8>)> {
    let cases: Vec<_> = fs::read_dir(root().join("fixtures/manifests").join(kind))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            (path.display().to_string(), fs::read(&path).unwrap())
        })
        .collect();
    assert!(!cases.is_empty(), "no {kind} fixtures found");
    cases
}

fn schema_accepts(bytes: &[u8]) -> bool {
    let schema = fs::read(root().join("schemas/module-manifest.v1.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&serde_json::from_slice(&schema).unwrap()).unwrap();
    validator.is_valid(&serde_json::from_slice(bytes).unwrap())
}

#[test]
fn valid_manifests_pass_both() {
    for (name, bytes) in fixtures("valid") {
        assert!(schema_accepts(&bytes), "schema rejected {name}");
        let manifest = Manifest::from_json(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let round_trip = serde_json::to_vec(&manifest).unwrap();
        assert!(schema_accepts(&round_trip), "round trip broke {name}");
        assert_eq!(Manifest::from_json(&round_trip).unwrap(), manifest);
    }
}

#[test]
fn structural_errors_fail_both() {
    for (name, bytes) in fixtures("invalid-schema") {
        assert!(!schema_accepts(&bytes), "schema accepted {name}");
        assert!(Manifest::from_json(&bytes).is_err(), "Rust accepted {name}");
    }
}

#[test]
fn semantic_errors_fail_in_rust() {
    for (name, bytes) in fixtures("invalid-semantic") {
        assert!(schema_accepts(&bytes), "{name} belongs in invalid-schema");
        assert!(Manifest::from_json(&bytes).is_err(), "Rust accepted {name}");
    }
}

/// A repeated key would let two parsers read one signed manifest differently.
/// JSON Schema cannot see it: the input is already a map by then.
#[test]
fn duplicate_object_keys_are_rejected() {
    let base =
        String::from_utf8(fs::read(root().join("fixtures/manifests/valid/full.json")).unwrap())
            .unwrap();
    let base =
        serde_json::to_string(&serde_json::from_str::<serde_json::Value>(&base).unwrap()).unwrap();
    Manifest::from_json(base.as_bytes()).unwrap();
    // Every object in the manifest, the maps and free-form schemas included:
    // repeat its first member, also spelled with an escape.
    let mut checked = 0;
    for (at, _) in base.match_indices('{') {
        let rest = &base[at + 1..];
        if !rest.starts_with('"') {
            continue;
        }
        let mut stream = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let key = stream.next().unwrap().unwrap();
        let after_key = &rest[stream.byte_offset() + 1..];
        let mut values =
            serde_json::Deserializer::from_str(after_key).into_iter::<serde_json::Value>();
        let value = values.next().unwrap().unwrap();
        let escaped = format!("\\u{:04x}{}", key.as_bytes()[0], &key[1..]);
        for spelling in [key.as_str(), escaped.as_str()] {
            let twice = format!("{}\"{spelling}\":{value},{rest}", &base[..=at]);
            let error = Manifest::from_json(twice.as_bytes()).err();
            assert!(
                error.is_some_and(|e| e.to_string().contains("duplicate")),
                "{key} at {at} was accepted twice"
            );
        }
        checked += 1;
    }
    assert!(checked > 10, "only {checked} objects");
}
