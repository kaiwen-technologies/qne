//! What a module author can find out without starting Qne.
//!
//! The rules for the manifest, file names and file types are the functions that Qne itself uses.
//! The Store has more rules, for example about pictures and texts; the registry checks those.

mod html;

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use qne_core::{
    ModuleId,
    manifest::{
        Capability, Manifest, ManifestError, Platform, Runtime, content_type, is_safe_relative_path,
    },
};
use semver::Version;

/// The version that `sdkRange` and `coreRange` are compared with. All of Qne has the same.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The folders that end up in a package. Others are the author's own business.
const PACKAGED: [&str; 4] = ["ui", "locales", "store", "migrations"];

/// More than any module has. Ends a walk through a wrong folder.
const MAX_FILES: usize = 4096;

/// Larger scripts and pages are not searched.
const MAX_SEARCHED: u64 = 5 << 20;

/// Qne does not install a package with a larger file.
const MAX_FILE: u64 = 64 << 20;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The module would not work as it is.
    pub problems: Vec<String>,
    /// Worth a look.
    pub notes: Vec<String>,
}

/// Looks at the module in `folder`. Finding nothing does not prove that it works.
pub fn check(folder: &Path) -> Report {
    let mut report = Report::default();
    let bytes = match fs::read(folder.join("manifest.json")) {
        Ok(bytes) => bytes,
        Err(error) => {
            report.problems.push(format!("manifest.json: {error}"));
            return report;
        }
    };
    let manifest = match Manifest::from_json(&bytes) {
        Ok(manifest) => manifest,
        Err(ManifestError::Rules(rules)) => {
            let rules = rules.iter().map(|rule| format!("manifest.json: {rule}"));
            report.problems.extend(rules);
            return report;
        }
        Err(error) => {
            report.problems.push(format!("manifest.json: {error}"));
            return report;
        }
    };
    let files = files(folder, &mut report);
    check_manifest(&manifest, &files, &mut report);
    check_texts(&manifest, folder, &mut report);
    check_files(&manifest, &files, &mut report);
    report
}

fn check_manifest(manifest: &Manifest, files: &BTreeMap<String, PathBuf>, report: &mut Report) {
    let Report { problems, notes } = report;
    if !matches!(manifest.runtime, Runtime::Isolated { .. }) {
        problems.push("runtime.tier: Qne can run only \"isolated\" so far".into());
    }
    if !manifest.platforms.contains(&Platform::WindowsX64) {
        problems.push("platforms: Qne exists only for windows-x64 so far".into());
    }
    let entrypoint = manifest.runtime.entrypoint();
    if !content_type(entrypoint).is_some_and(|kind| kind.starts_with("text/html")) {
        problems.push("runtime.entrypoint: must end in .html".into());
    }
    if !files.contains_key(entrypoint) {
        problems.push(format!(
            "runtime.entrypoint: there is no {entrypoint} in {}",
            PACKAGED.join(", ")
        ));
    }
    if !files.contains_key(&manifest.icon) {
        notes.push(format!("icon: there is no {}", manifest.icon));
    }
    if let Ok(version) = Version::parse(VERSION) {
        for (name, range) in [
            ("sdkRange", &manifest.sdk_range),
            ("coreRange", &manifest.core_range),
        ] {
            if !range.matches(&version) {
                problems.push(format!("{name}: {range} leaves out this Qne, {version}"));
            }
        }
    }
    for request in &manifest.permissions {
        match request.capability {
            Capability::NetworkFetch
            | Capability::ClipboardWrite
            | Capability::StorageModule
            | Capability::NotificationsShow
            | Capability::JobsEnqueue => {}
            Capability::ClipboardRead => notes.push(format!(
                "permissions: Qne has nothing for {} yet",
                name_of(request.capability)
            )),
        }
    }
}

fn name_of(capability: Capability) -> String {
    let name = serde_json::to_value(capability).unwrap_or_default();
    name.as_str().unwrap_or_default().to_owned()
}

/// Every text that the manifest refers to, in both languages of Qne.
fn check_texts(manifest: &Manifest, folder: &Path, report: &mut Report) {
    let contributes = &manifest.contributes;
    let keys = [&manifest.name_key]
        .into_iter()
        .chain(manifest.permissions.iter().map(|p| &p.reason_key))
        .chain(contributes.routes.iter().map(|r| &r.title_key))
        .chain(contributes.actions.iter().map(|a| &a.title_key))
        .chain(contributes.widgets.iter().map(|w| &w.title_key));
    let keys: Vec<_> = keys.collect();
    for language in ["en", "tr"] {
        let name = format!("locales/{language}.json");
        let bytes = match fs::read(folder.join(&name)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                report.notes.push(format!("there is no {name}"));
                continue;
            }
            Err(error) => {
                report.problems.push(format!("{name}: {error}"));
                continue;
            }
        };
        match serde_json::from_slice::<BTreeMap<String, String>>(&bytes) {
            Ok(texts) => {
                for key in keys.iter().filter(|key| !texts.contains_key(**key)) {
                    report.notes.push(format!("{name}: {key} is missing"));
                }
            }
            // Qne refuses the module for this.
            Err(error) => report.problems.push(format!("{name}: {error}")),
        }
    }
}

fn check_files(manifest: &Manifest, files: &BTreeMap<String, PathBuf>, report: &mut Report) {
    let asks =
        |capability| (manifest.permissions.iter()).any(|request| request.capability == capability);
    let uses = [
        ("qne.fetch", Capability::NetworkFetch),
        ("qne.clipboard.writeText", Capability::ClipboardWrite),
        ("qne.storage", Capability::StorageModule),
        ("qne.notifications", Capability::NotificationsShow),
        ("qne.jobs", Capability::JobsEnqueue),
    ];
    for (name, path) in files {
        if fs::metadata(path).is_ok_and(|file| file.len() > MAX_FILE) {
            (report.problems).push(format!(
                "{name}: files may have up to {} MiB",
                MAX_FILE >> 20
            ));
        }
        let Some(kind) = content_type(name) else {
            if name.starts_with("ui/") {
                (report.notes).push(format!("{name}: Qne does not serve files of this type"));
            }
            continue;
        };
        let page = kind.starts_with("text/html");
        if !page && !kind.starts_with("text/javascript") {
            continue;
        }
        if !fs::metadata(path).is_ok_and(|file| file.len() <= MAX_SEARCHED) {
            report
                .notes
                .push(format!("{name}: too large to be searched"));
            continue;
        }
        let text = match fs::read(path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => {
                report.problems.push(format!("{name}: {error}"));
                continue;
            }
        };
        if page {
            let blocked = html::blocked(&text).into_iter();
            (report.problems).extend(blocked.map(|what| format!("{name}: Qne blocks {what}")));
        }
        for (call, capability) in uses {
            if text.contains(call) && !asks(capability) {
                report.notes.push(format!(
                    "{name}: {call} needs the permission {}",
                    name_of(capability)
                ));
            }
        }
    }
}

/// The files of the package by their name in it.
fn files(folder: &Path, report: &mut Report) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    let mut folders: Vec<_> = PACKAGED.iter().map(|name| (*name).to_owned()).collect();
    while let Some(parent) = folders.pop() {
        let entries = match fs::read_dir(folder.join(&parent)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                report.problems.push(format!("{parent}: {error}"));
                continue;
            }
        };
        for entry in entries {
            let (name, kind, path) = match entry.and_then(|e| Ok((e.file_type()?, e))) {
                Ok((kind, entry)) => (entry.file_name(), kind, entry.path()),
                Err(error) => {
                    report.problems.push(format!("{parent}: {error}"));
                    continue;
                }
            };
            let name = format!("{parent}/{}", name.to_string_lossy());
            if found.len() + folders.len() >= MAX_FILES {
                (report.problems).push(format!("there are more than {MAX_FILES} files"));
                return found;
            }
            if !is_safe_relative_path(&name) {
                report.problems.push(format!(
                    "{name}: only letters without accents, digits, dots, - and _ may be in a name"
                ));
            } else if kind.is_dir() {
                folders.push(name);
            } else if kind.is_file() {
                found.insert(name, path);
            } else {
                report
                    .problems
                    .push(format!("{name}: links are not allowed"));
            }
        }
    }
    found
}

const TEMPLATE: [(&str, &str); 6] = [
    ("manifest.json", include_str!("../template/manifest.json")),
    ("ui/index.html", include_str!("../template/ui/index.html")),
    ("ui/main.js", include_str!("../template/ui/main.js")),
    ("ui/style.css", include_str!("../template/ui/style.css")),
    (
        "locales/en.json",
        include_str!("../template/locales/en.json"),
    ),
    (
        "locales/tr.json",
        include_str!("../template/locales/tr.json"),
    ),
];

/// Writes a small module that runs. `folder` must not exist, so nothing is overwritten.
pub fn create(id: &str, folder: &Path) -> Result<(), String> {
    let id: ModuleId = id.parse().map_err(|error| format!("{id}: {error}"))?;
    let publisher = id.as_str().split('.').next().unwrap_or_default();
    let write = || {
        fs::create_dir(folder)?;
        for (name, text) in TEMPLATE {
            let path = folder.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let text = text
                .replace("{{id}}", id.as_str())
                .replace("{{publisher}}", publisher)
                .replace("{{version}}", VERSION);
            fs::write(path, text)?;
        }
        Ok(())
    };
    write().map_err(|error: io::Error| format!("{}: {error}", folder.display()))
}
