//! Module manifest v1 (ADR-0002).
//!
//! `schemas/module-manifest.v1.schema.json` describes the structure. This module
//! also enforces the rules a JSON Schema cannot express. The manifest is a
//! module's claim about itself: it never proves publisher identity.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::unique_keys::UniqueKeys;
use crate::{ContributionId, ModuleId};

pub const SCHEMA_VERSION: u32 = 1;
/// Upper bound on manifest size, checked before parsing.
pub const MAX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub id: ModuleId,
    pub publisher: String,
    pub version: Version,
    pub name_key: String,
    pub icon: String,
    pub sdk_range: VersionReq,
    pub core_range: VersionReq,
    pub platforms: BTreeSet<Platform>,
    pub runtime: Runtime,
    #[serde(default)]
    pub dependencies: BTreeMap<ModuleId, VersionReq>,
    #[serde(default)]
    pub optional_integrations: BTreeMap<ModuleId, VersionReq>,
    #[serde(default)]
    pub permissions: Vec<PermissionRequest>,
    #[serde(default)]
    pub activation_events: Vec<ActivationEvent>,
    #[serde(default)]
    pub contributes: Contributions,
    /// Version of the module's own data. Zero means it stores nothing.
    #[serde(default)]
    pub data_schema_version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    WindowsX64,
    WindowsArm64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tier", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Runtime {
    /// Host-rendered UI described by data. No module code runs.
    Declarative { entrypoint: String },
    /// Module code in its own isolated context.
    Isolated { entrypoint: String },
    /// Code in the main React context. Only for packages that trusted registry
    /// metadata marks as official; the manifest alone cannot grant this.
    Trusted { entrypoint: String },
}

impl Runtime {
    pub fn entrypoint(&self) -> &str {
        match self {
            Self::Declarative { entrypoint }
            | Self::Isolated { entrypoint }
            | Self::Trusted { entrypoint } => entrypoint,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Capability {
    #[serde(rename = "storage.module")]
    StorageModule,
    #[serde(rename = "notifications.show")]
    NotificationsShow,
    #[serde(rename = "clipboard.read")]
    ClipboardRead,
    #[serde(rename = "clipboard.write")]
    ClipboardWrite,
    #[serde(rename = "network.fetch")]
    NetworkFetch,
    #[serde(rename = "jobs.enqueue")]
    JobsEnqueue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermissionRequest {
    pub capability: Capability,
    /// Localized explanation shown to the user.
    pub reason_key: String,
    /// Exact HTTPS host names. Required for `network.fetch`, forbidden otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ActivationEvent {
    Route(ContributionId),
    Action(ContributionId),
    Widget(ContributionId),
}

impl TryFrom<String> for ActivationEvent {
    type Error = String;
    fn try_from(value: String) -> Result<Self, String> {
        let (kind, id) = value.split_once(':').ok_or("expected <event>:<id>")?;
        let id = id.parse().map_err(|e| format!("{e}"))?;
        match kind {
            "onRoute" => Ok(Self::Route(id)),
            "onAction" => Ok(Self::Action(id)),
            "onWidget" => Ok(Self::Widget(id)),
            _ => Err("unknown activation event".into()),
        }
    }
}

impl From<ActivationEvent> for String {
    fn from(value: ActivationEvent) -> Self {
        match value {
            ActivationEvent::Route(id) => format!("onRoute:{id}"),
            ActivationEvent::Action(id) => format!("onAction:{id}"),
            ActivationEvent::Widget(id) => format!("onWidget:{id}"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Contributions {
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub widgets: Vec<Widget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    pub id: ContributionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<ContributionId>,
    pub path: String,
    pub title_key: String,
    /// Locale to alternative names, used for search and voice.
    #[serde(default)]
    pub aliases: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Risk {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Action {
    pub id: ContributionId,
    pub title_key: String,
    #[serde(default)]
    pub aliases: BTreeMap<String, Vec<String>>,
    /// JSON Schema for the parameters.
    pub parameters: Value,
    pub risk: Risk,
    #[serde(default)]
    pub requires_confirmation: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_action_id: Option<ContributionId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Widget {
    pub id: ContributionId,
    pub title_key: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("manifest is larger than {MAX_BYTES} bytes")]
    TooLarge,
    #[error("manifest is not valid: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("manifest breaks {} rule(s): {}", .0.len(), .0.join("; "))]
    Rules(Vec<String>),
}

impl Manifest {
    pub fn from_json(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > MAX_BYTES {
            return Err(ManifestError::TooLarge);
        }
        serde_json::from_slice::<UniqueKeys>(bytes)?;
        let manifest: Self = serde_json::from_slice(bytes)?;
        let problems = manifest.problems();
        if problems.is_empty() {
            Ok(manifest)
        } else {
            Err(ManifestError::Rules(problems))
        }
    }

    /// Every broken rule, so an author sees them all at once.
    fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.schema_version != SCHEMA_VERSION {
            out.push(format!("unsupported schemaVersion {}", self.schema_version));
        }
        if self.platforms.is_empty() {
            out.push("platforms is empty".into());
        }
        if !is_safe_relative_path(self.runtime.entrypoint()) {
            out.push("runtime.entrypoint is not a safe relative path".into());
        }
        if !is_safe_relative_path(&self.icon) {
            out.push("icon is not a safe relative path".into());
        }
        for id in self
            .dependencies
            .keys()
            .chain(self.optional_integrations.keys())
        {
            if *id == self.id {
                out.push("module depends on itself".into());
            }
        }
        for id in self.dependencies.keys() {
            if self.optional_integrations.contains_key(id) {
                out.push(format!("{id} is both required and optional"));
            }
        }
        self.check_permissions(&mut out);
        self.check_contributions(&mut out);
        out
    }

    fn check_permissions(&self, out: &mut Vec<String>) {
        let mut seen = HashSet::new();
        for request in &self.permissions {
            if !seen.insert(request.capability) {
                out.push(format!("{:?} is requested twice", request.capability));
            }
            let needs_hosts = request.capability == Capability::NetworkFetch;
            if needs_hosts == request.hosts.is_empty() {
                out.push(format!(
                    "{:?}: hosts must be listed for network.fetch and only there",
                    request.capability
                ));
            }
            for host in &request.hosts {
                if !is_exact_host(host) {
                    out.push(format!("{host:?} is not an exact public host name"));
                }
            }
        }
    }

    fn check_contributions(&self, out: &mut Vec<String>) {
        let c = &self.contributes;
        let routes: HashSet<_> = c.routes.iter().map(|r| &r.id).collect();
        let actions: HashSet<_> = c.actions.iter().map(|a| &a.id).collect();
        let widgets: HashSet<_> = c.widgets.iter().map(|w| &w.id).collect();

        let mut seen = HashSet::new();
        let all = (c.routes.iter().map(|r| &r.id))
            .chain(c.actions.iter().map(|a| &a.id))
            .chain(c.widgets.iter().map(|w| &w.id));
        for id in all {
            if !self.id.owns(id) {
                out.push(format!("{id} is outside the namespace of {}", self.id));
            }
            if !seen.insert(id) {
                out.push(format!("{id} is declared twice"));
            }
        }

        let mut paths = HashSet::new();
        for route in &c.routes {
            if !paths.insert(&route.path) {
                out.push(format!("route path {} is declared twice", route.path));
            }
            if let Some(parent) = &route.parent_id
                && !routes.contains(parent)
            {
                out.push(format!("{} has unknown parent {parent}", route.id));
            }
        }
        self.check_route_cycles(out);

        for action in &c.actions {
            if action.risk >= Risk::High && !action.requires_confirmation {
                out.push(format!("{} is high risk but not confirmed", action.id));
            }
            if let Some(undo) = &action.undo_action_id
                && !actions.contains(undo)
            {
                out.push(format!("{} has unknown undo action {undo}", action.id));
            }
        }
        for event in &self.activation_events {
            let (known, id) = match event {
                ActivationEvent::Route(id) => (routes.contains(id), id),
                ActivationEvent::Action(id) => (actions.contains(id), id),
                ActivationEvent::Widget(id) => (widgets.contains(id), id),
            };
            if !known {
                out.push(format!("activation event refers to undeclared {id}"));
            }
        }
    }

    fn check_route_cycles(&self, out: &mut Vec<String>) {
        let parents: BTreeMap<_, _> = self
            .contributes
            .routes
            .iter()
            .filter_map(|r| r.parent_id.as_ref().map(|p| (&r.id, p)))
            .collect();
        for start in parents.keys() {
            let mut current = *start;
            // A chain longer than the number of edges must repeat a route.
            for _ in 0..parents.len() {
                match parents.get(current) {
                    Some(next) => current = next,
                    None => break,
                }
            }
            if parents.contains_key(current) {
                out.push(format!("{start} is in or under a parent cycle"));
            }
        }
    }
}

/// A forward-slash path that stays inside the package on Windows.
pub fn is_safe_relative_path(path: &str) -> bool {
    const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];
    !path.is_empty()
        && path.len() <= 240
        && path.split('/').all(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
            let numbered_device = stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && stem.ends_with(|c: char| c.is_ascii_digit());
            !part.is_empty()
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
                && !RESERVED.contains(&stem.as_str())
                && !numbered_device
        })
}

/// The type that Qne serves a module's file with. It serves no other files.
pub fn content_type(path: &str) -> Option<&'static str> {
    Some(match path.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => return None,
    })
}

/// A plain DNS name: no wildcard, port, IP address or local name.
fn is_exact_host(host: &str) -> bool {
    let labels: Vec<_> = host.split('.').collect();
    let last = labels.last().copied().unwrap_or("");
    host.len() <= 253
        && labels.len() >= 2
        && last.bytes().any(|b| b.is_ascii_lowercase())
        && !matches!(last, "local" | "localhost" | "internal")
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_paths_are_rejected() {
        for bad in [
            "",
            "/a",
            "a//b",
            "../a",
            "a/../b",
            "./a",
            "a\\b",
            "c:/a",
            "a/",
            "nul",
            "x/COM1.js",
            "a.",
            "a b",
            "a\0b",
        ] {
            assert!(!is_safe_relative_path(bad), "{bad:?} was accepted");
        }
        assert!(is_safe_relative_path("ui/index.html"));
    }

    #[test]
    fn only_exact_public_hosts_are_accepted() {
        for bad in [
            "*.example.com",
            "example.com:80",
            "localhost",
            "127.0.0.1",
            "a.local",
            "[::1]",
            "-a.com",
            "EXAMPLE.com",
            "0x7f.1",
        ] {
            assert!(!is_exact_host(bad), "{bad:?} was accepted");
        }
        assert!(is_exact_host("api.open-meteo.com"));
    }

    #[test]
    fn oversized_input_is_rejected_before_parsing() {
        let bytes = vec![b' '; MAX_BYTES + 1];
        assert!(matches!(
            Manifest::from_json(&bytes),
            Err(ManifestError::TooLarge)
        ));
    }
}
