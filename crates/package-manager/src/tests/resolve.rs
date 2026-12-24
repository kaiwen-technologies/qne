use std::collections::BTreeMap;

use qne_core::{ModuleId, manifest::PermissionRequest, module_state::UpdateStatus};
use semver::{Version, VersionReq};
use serde_json::json;

use super::kit::*;
use crate::{Installed, ResolveError, TrustStore, permission_diff, plan};

type Deps = BTreeMap<ModuleId, VersionReq>;
/// `(module, version, [(dependency, range)])`.
type Releases<'a> = &'a [(&'a str, &'a str, &'a [(&'a str, &'a str)])];

/// A catalog from `(module, version, coreRange)` and the revocations given.
fn catalog(releases: &[(&str, &str, &str)], revoked: &[(&str, &str)]) -> TrustStore {
    let registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let mut modules: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for (name, version, core) in releases {
        let release = Spec::new(name, version)
            .with("coreRange", json!(core))
            .package()
            .release();
        modules.entry(name).or_default().push(release);
    }
    let payload = catalog_payload(
        1,
        modules
            .into_iter()
            .map(|(name, releases)| module(name, "qne-official", releases))
            .collect(),
        revoked.iter().map(|(m, v)| revocation(m, v)).collect(),
    );
    let mut trust = TrustStore::open(dir.path(), &registry.root()).unwrap();
    trust
        .update_catalog(&registry.catalog(&payload), now())
        .unwrap();
    trust
}

const ANY: &str = ">=0.1.0";
const FUTURE: &str = ">=9.0.0";

#[test]
fn update_check_picks_the_newest_usable_release_and_never_downgrades() {
    let trust = catalog(
        &[
            ("official.a", "1.0.0", ANY),
            ("official.a", "1.2.0", ANY),
            ("official.a", "1.3.0", ANY),
            ("official.a", "2.0.0", FUTURE),
            ("official.a", "3.0.0-rc.1", ANY),
        ],
        &[("official.a", "=1.3.0")],
    );
    let check = |installed: &str| {
        let result = trust.check_update(
            &id("official.a"),
            &installed.parse().unwrap(),
            &environment(),
            now(),
        );
        (result.status, result.target.map(|v| v.to_string()))
    };
    assert_eq!(
        check("1.0.0"),
        (UpdateStatus::Available, Some("1.2.0".into()))
    );
    assert_eq!(check("1.2.0"), (UpdateStatus::Blocked, None));
    assert_eq!(check("2.0.0"), (UpdateStatus::Current, None));
    assert_eq!(check("5.0.0"), (UpdateStatus::Current, None));
    // An expired catalog answers nothing.
    let stale = trust.check_update(
        &id("official.a"),
        &"1.0.0".parse().unwrap(),
        &environment(),
        later(),
    );
    assert_eq!(stale.status, UpdateStatus::Unknown);
}

#[test]
fn permission_changes_are_reported() {
    let requests = |value: serde_json::Value| -> Vec<PermissionRequest> {
        serde_json::from_value(value).unwrap()
    };
    let old = requests(json!([
        {"capability": "storage.module", "reasonKey": "s"},
        {"capability": "network.fetch", "reasonKey": "n", "hosts": ["a.example.com"]},
    ]));
    let new = requests(json!([
        {"capability": "clipboard.read", "reasonKey": "c"},
        {"capability": "network.fetch", "reasonKey": "n",
         "hosts": ["a.example.com", "b.example.com"]},
    ]));
    let diff = permission_diff(&old, &new);
    assert_eq!(diff.added.len(), 2);
    assert_eq!(diff.removed.len(), 1);
    assert_eq!(permission_diff(&new, &new), Default::default());
}

fn deps(list: &[(&str, &str)]) -> Deps {
    list.iter()
        .map(|(m, r)| (id(m), r.parse().unwrap()))
        .collect()
}

fn solve(
    trust: &TrustStore,
    installed: Releases,
    graph: Releases,
) -> Result<Vec<String>, ResolveError> {
    let installed = installed
        .iter()
        .map(|(module, version, needs)| {
            let record = Installed {
                version: version.parse().unwrap(),
                sha256: String::new(),
                publisher: "qne-official".into(),
                data_schema_version: 1,
                dependencies: deps(needs),
                permissions: vec![],
            };
            (id(module), record)
        })
        .collect();
    let lookup = |module: &ModuleId, version: &Version| {
        graph
            .iter()
            .find(|(m, v, _)| *m == module.as_str() && *v == version.to_string())
            .map(|(_, _, needs)| deps(needs))
    };
    let order = plan(
        trust,
        &environment(),
        now(),
        &id("official.a"),
        &VersionReq::STAR,
        &installed,
        &lookup,
    )?;
    Ok(order.into_iter().map(|(m, v)| format!("{m}@{v}")).collect())
}

#[test]
fn dependencies_are_planned_first() {
    let trust = catalog(
        &[
            ("official.a", "1.0.0", ANY),
            ("official.b", "1.0.0", ANY),
            ("official.b", "2.0.0", ANY),
            ("official.c", "1.0.0", ANY),
        ],
        &[],
    );
    let graph: Releases = &[
        (
            "official.a",
            "1.0.0",
            &[("official.b", "^1"), ("official.c", "^1")],
        ),
        ("official.b", "1.0.0", &[("official.c", "^1")]),
        ("official.c", "1.0.0", &[]),
    ];
    assert_eq!(
        solve(&trust, &[], graph).unwrap(),
        ["official.c@1.0.0", "official.b@1.0.0", "official.a@1.0.0"]
    );
    // What already fits stays as it is, and nothing to do is an empty plan.
    let have: Releases = &[("official.c", "1.0.0", &[])];
    assert_eq!(
        solve(&trust, have, graph).unwrap(),
        ["official.b@1.0.0", "official.a@1.0.0"]
    );
    let done: Releases = &[("official.a", "1.0.0", &[])];
    assert!(solve(&trust, done, graph).unwrap().is_empty());
}

#[test]
fn cycles_conflicts_and_gaps_are_errors() {
    let trust = catalog(
        &[
            ("official.a", "1.0.0", ANY),
            ("official.b", "1.0.0", ANY),
            ("official.b", "2.0.0", ANY),
            ("official.c", "1.0.0", ANY),
        ],
        &[],
    );
    let cycle = solve(
        &trust,
        &[],
        &[
            ("official.a", "1.0.0", &[("official.b", "^1")]),
            ("official.b", "1.0.0", &[("official.a", "^1")]),
        ],
    );
    assert!(matches!(cycle, Err(ResolveError::Cycle(_))), "{cycle:?}");

    let conflict = solve(
        &trust,
        &[],
        &[
            (
                "official.a",
                "1.0.0",
                &[("official.b", "^1"), ("official.c", "^1")],
            ),
            ("official.b", "1.0.0", &[]),
            ("official.c", "1.0.0", &[("official.b", "^2")]),
        ],
    );
    assert!(
        matches!(conflict, Err(ResolveError::Conflict { .. })),
        "{conflict:?}"
    );

    let dependent: Releases = &[
        ("official.b", "1.0.0", &[]),
        ("official.c", "1.0.0", &[("official.b", "^1")]),
    ];
    let breaking = solve(
        &trust,
        dependent,
        &[
            ("official.a", "1.0.0", &[("official.b", "^2")]),
            ("official.b", "2.0.0", &[]),
        ],
    );
    assert!(
        matches!(breaking, Err(ResolveError::Conflict { .. })),
        "{breaking:?}"
    );

    let missing = solve(
        &trust,
        &[],
        &[("official.a", "1.0.0", &[("official.x", "^1")])],
    );
    assert!(
        matches!(missing, Err(ResolveError::Unsatisfiable(..))),
        "{missing:?}"
    );
    let unknown = solve(&trust, &[], &[]);
    assert!(
        matches!(unknown, Err(ResolveError::DependenciesUnknown(..))),
        "{unknown:?}"
    );
}
