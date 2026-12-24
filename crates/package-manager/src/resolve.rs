//! Choosing versions. Deterministic and without backtracking: a constraint that
//! the newest choice cannot meet is reported as a conflict.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    time::SystemTime,
};

use qne_core::{
    ModuleId,
    manifest::{Capability, PermissionRequest},
    module_state::UpdateStatus,
};
use semver::{Version, VersionReq};

use crate::{Catalog, Environment, Installed, Release, TrustError, TrustStore};

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error(transparent)]
    Trust(#[from] TrustError),
    #[error("no installable version of {0} satisfies {1}")]
    Unsatisfiable(ModuleId, VersionReq),
    #[error("{module} {chosen} does not satisfy {required}")]
    Conflict {
        module: ModuleId,
        chosen: Version,
        required: VersionReq,
    },
    #[error("dependency cycle through {0}")]
    Cycle(ModuleId),
    /// What is installed is revoked and nothing newer can replace it.
    #[error("{0} {1} is revoked and has no replacement")]
    Revoked(ModuleId, Version),
    /// The catalog does not list dependencies, so the caller has to download
    /// this release, read its verified manifest and resolve again.
    #[error("dependencies of {0} {1} are not known yet")]
    DependenciesUnknown(ModuleId, Version),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheck {
    pub status: UpdateStatus,
    pub target: Option<Version>,
    /// Why the installed version is revoked. It must not run.
    pub revoked: Option<String>,
}

impl TrustStore {
    /// Never offers a lower version than the installed one.
    pub fn check_update(
        &self,
        module: &ModuleId,
        installed: &Version,
        environment: &Environment,
        now: SystemTime,
    ) -> UpdateCheck {
        let revoked = self.revocation(module, installed).map(|r| r.reason.clone());
        let unknown = UpdateCheck {
            status: UpdateStatus::Unknown,
            target: None,
            revoked: revoked.clone(),
        };
        let Ok(catalog) = self.current_catalog(now) else {
            return unknown;
        };
        let Some(entry) = catalog.module(module) else {
            return unknown;
        };
        let newer = |v: &Version| v.cmp_precedence(installed) == Ordering::Greater;
        let target = best_release(catalog, module, &VersionReq::STAR, environment)
            .map(|r| r.version.clone())
            .filter(newer);
        let status = if target.is_some() {
            UpdateStatus::Available
        } else if revoked.is_some()
            || (entry.releases.iter()).any(|r| r.version.pre.is_empty() && newer(&r.version))
        {
            UpdateStatus::Blocked
        } else {
            UpdateStatus::Current
        };
        UpdateCheck {
            status,
            target,
            revoked,
        }
    }
}

/// The newest release that could be installed now and satisfies `range`.
fn best_release<'a>(
    catalog: &'a Catalog,
    module: &ModuleId,
    range: &VersionReq,
    environment: &Environment,
) -> Option<&'a Release> {
    catalog
        .module(module)?
        .releases
        .iter()
        .filter(|r| {
            r.version.pre.is_empty()
                && range.matches(&r.version)
                && environment.accepts(r)
                && catalog.revocation(module, &r.version).is_none()
        })
        .max_by(|a, b| a.version.cmp_precedence(&b.version))
}

/// Returns the manifest dependencies of a release, if the caller has them.
pub type DependencyLookup<'a> =
    dyn Fn(&ModuleId, &Version) -> Option<BTreeMap<ModuleId, VersionReq>> + 'a;

/// What has to be installed or updated, dependencies first, so that `module`
/// satisfies `range`.
pub fn plan(
    trust: &TrustStore,
    environment: &Environment,
    now: SystemTime,
    module: &ModuleId,
    range: &VersionReq,
    installed: &BTreeMap<ModuleId, Installed>,
    dependencies: &DependencyLookup<'_>,
) -> Result<Vec<(ModuleId, Version)>, ResolveError> {
    let mut planner = Planner {
        catalog: trust.current_catalog(now)?,
        environment,
        installed,
        dependencies,
        chosen: BTreeMap::new(),
        path: BTreeSet::new(),
        order: Vec::new(),
    };
    planner.visit(module, range, true)?;
    // Modules that stay as they are must still accept what changes.
    for (dependent, record) in installed {
        if planner.chosen.contains_key(dependent) {
            continue;
        }
        for (dependency, required) in &record.dependencies {
            if let Some(chosen) = planner.chosen.get(dependency)
                && !required.matches(chosen)
            {
                return Err(ResolveError::Conflict {
                    module: dependency.clone(),
                    chosen: chosen.clone(),
                    required: required.clone(),
                });
            }
        }
    }
    Ok(planner.order)
}

struct Planner<'a> {
    catalog: &'a Catalog,
    environment: &'a Environment,
    installed: &'a BTreeMap<ModuleId, Installed>,
    dependencies: &'a DependencyLookup<'a>,
    chosen: BTreeMap<ModuleId, Version>,
    path: BTreeSet<ModuleId>,
    order: Vec<(ModuleId, Version)>,
}

impl Planner<'_> {
    /// `requested` asks for the newest version; dependencies keep what is
    /// installed if it already fits.
    fn visit(
        &mut self,
        module: &ModuleId,
        range: &VersionReq,
        requested: bool,
    ) -> Result<(), ResolveError> {
        if self.path.contains(module) {
            return Err(ResolveError::Cycle(module.clone()));
        }
        if let Some(chosen) = self.chosen.get(module) {
            return if range.matches(chosen) {
                Ok(())
            } else {
                Err(ResolveError::Conflict {
                    module: module.clone(),
                    chosen: chosen.clone(),
                    required: range.clone(),
                })
            };
        }
        let current = self.installed.get(module);
        let revoked = current.filter(|c| self.catalog.revocation(module, &c.version).is_some());
        let fits = current.filter(|c| range.matches(&c.version) && revoked.is_none());
        let newest = best_release(self.catalog, module, range, self.environment)
            .map(|r| &r.version)
            .filter(|v| current.is_none_or(|c| v.cmp_precedence(&c.version) == Ordering::Greater));
        let (version, needs, change) = match (fits, newest) {
            (Some(fits), newest) if !requested || newest.is_none() => {
                (fits.version.clone(), fits.dependencies.clone(), false)
            }
            (_, Some(newest)) => {
                let needs = (self.dependencies)(module, newest).ok_or_else(|| {
                    ResolveError::DependenciesUnknown(module.clone(), newest.clone())
                })?;
                (newest.clone(), needs, true)
            }
            (_, None) => {
                if let Some(revoked) = revoked {
                    let version = revoked.version.clone();
                    return Err(ResolveError::Revoked(module.clone(), version));
                }
                return Err(ResolveError::Unsatisfiable(module.clone(), range.clone()));
            }
        };
        self.chosen.insert(module.clone(), version.clone());
        self.path.insert(module.clone());
        for (dependency, required) in &needs {
            self.visit(dependency, required, false)?;
        }
        self.path.remove(module);
        if change {
            self.order.push((module.clone(), version));
        }
        Ok(())
    }
}

/// What an update asks for that the installed version did not, and the reverse.
/// A network host counts separately.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionDiff {
    pub added: BTreeSet<(Capability, Option<String>)>,
    pub removed: BTreeSet<(Capability, Option<String>)>,
}

pub fn permission_diff(
    installed: &[PermissionRequest],
    target: &[PermissionRequest],
) -> PermissionDiff {
    let flatten = |requests: &[PermissionRequest]| {
        let mut out = BTreeSet::new();
        for request in requests {
            if request.hosts.is_empty() {
                out.insert((request.capability, None));
            }
            for host in &request.hosts {
                out.insert((request.capability, Some(host.clone())));
            }
        }
        out
    };
    let (old, new) = (flatten(installed), flatten(target));
    PermissionDiff {
        added: new.difference(&old).cloned().collect(),
        removed: old.difference(&new).cloned().collect(),
    }
}
