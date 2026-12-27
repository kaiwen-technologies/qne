//! Builders for keys, signed metadata, packages and a module data hook.

use std::{
    fs, io,
    io::Write,
    path::Path,
    time::{Duration, SystemTime},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use flate2::{Compression, Crc, write::DeflateEncoder};
use qne_core::{ModuleId, manifest::Platform};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    Authorized, DataVersion, Environment, Migration, MigrationStep, TrustStore,
    envelope::{hex, key_id, pae},
    fsutil::failpoint,
};

pub const ROOT: &str = "application/vnd.qne.root.v1+json";
pub const CATALOG: &str = "application/vnd.qne.catalog.v1+json";
pub const EXPIRES: &str = "2027-06-01T00:00:00Z";

/// 2026-12-24T00:00:00Z
pub fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_070_400)
}

/// 2028-01-01T00:00:00Z, after [`EXPIRES`].
pub fn later() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_830_297_600)
}

pub fn environment() -> Environment {
    Environment {
        core_version: "0.1.0".parse().unwrap(),
        sdk_version: "0.1.0".parse().unwrap(),
        platform: Platform::WindowsX64,
    }
}

pub fn id(value: &str) -> ModuleId {
    value.parse().unwrap()
}

pub struct Key(SigningKey);

impl Key {
    pub fn new() -> Self {
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).unwrap();
        Self(SigningKey::from_bytes(&seed))
    }

    pub fn public(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }

    pub fn id(&self) -> String {
        key_id(&self.public())
    }

    pub fn signature(&self, payload_type: &str, payload: &[u8]) -> Value {
        let signature = self.0.sign(&pae(payload_type, payload));
        json!({"keyid": self.id(), "sig": STANDARD.encode(signature.to_bytes())})
    }
}

pub fn envelope(payload_type: &str, payload: &[u8], signatures: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "payloadType": payload_type,
        "payload": STANDARD.encode(payload),
        "signatures": signatures,
    }))
    .unwrap()
}

pub fn sign(payload_type: &str, payload: &Value, keys: &[&Key]) -> Vec<u8> {
    let bytes = serde_json::to_vec(payload).unwrap();
    let signatures = keys
        .iter()
        .map(|k| k.signature(payload_type, &bytes))
        .collect();
    envelope(payload_type, &bytes, signatures)
}

pub fn root_payload(version: u64, root: (&[&Key], u64), catalog: (&[&Key], u64)) -> Value {
    let keys: serde_json::Map<String, Value> = root
        .0
        .iter()
        .chain(catalog.0)
        .map(|k| {
            let public = STANDARD.encode(k.public());
            (k.id(), json!({"algorithm": "ed25519", "publicKey": public}))
        })
        .collect();
    let role = |(keys, threshold): (&[&Key], u64)| json!({"keyIds": keys.iter().map(|k| k.id()).collect::<Vec<_>>(), "threshold": threshold});
    json!({
        "schemaVersion": 1,
        "version": version,
        "expiresAt": EXPIRES,
        "keys": keys,
        "roles": {"root": role(root), "catalog": role(catalog)},
    })
}

pub fn catalog_payload(version: u64, modules: Vec<Value>, revocations: Vec<Value>) -> Value {
    json!({
        "schemaVersion": 1,
        "version": version,
        "generatedAt": "2026-12-01T00:00:00Z",
        "expiresAt": EXPIRES,
        "publishers": [
            {"id": "qne-official", "displayName": "Qne", "official": true},
            {"id": "someone", "displayName": "Someone", "official": false},
        ],
        "modules": modules,
        "revocations": revocations,
    })
}

pub fn revocation(module: &str, versions: &str) -> Value {
    json!({
        "moduleId": module,
        "versions": versions,
        "reason": "bad",
        "revokedAt": "2026-12-02T00:00:00Z",
    })
}

/// A module release to be packaged.
#[derive(Clone)]
pub struct Spec {
    pub manifest: Value,
}

impl Spec {
    pub fn new(module: &str, version: &str) -> Self {
        Self {
            manifest: json!({
                "schemaVersion": 1,
                "id": module,
                "publisher": "qne-official",
                "version": version,
                "nameKey": "module.name",
                "icon": "icon.png",
                "sdkRange": "^0.1",
                "coreRange": ">=0.1.0, <0.2.0",
                "platforms": ["windows-x64"],
                "runtime": {"tier": "isolated", "entrypoint": "ui/index.html"},
                "dataSchemaVersion": 1,
            }),
        }
    }

    pub fn with(mut self, field: &str, value: Value) -> Self {
        self.manifest[field] = value;
        self
    }

    pub fn module(&self) -> &str {
        self.manifest["id"].as_str().unwrap()
    }

    pub fn version(&self) -> &str {
        self.manifest["version"].as_str().unwrap()
    }

    pub fn package(&self) -> Package {
        let manifest = serde_json::to_vec(&self.manifest).unwrap();
        let page = format!("<p>{} {}</p>", self.module(), self.version()).repeat(2000);
        let bytes = zip(&[
            Entry::new("manifest.json", &manifest),
            Entry::new("ui/index.html", page.as_bytes()).deflated(),
        ]);
        Package {
            spec: self.clone(),
            manifest,
            bytes,
        }
    }
}

pub struct Package {
    pub spec: Spec,
    pub manifest: Vec<u8>,
    pub bytes: Vec<u8>,
}

pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

impl Package {
    /// The catalog's description of this package.
    pub fn release(&self) -> Value {
        let m = &self.spec.manifest;
        let permissions = m.get("permissions").cloned().unwrap_or(json!([]));
        json!({
            "version": m["version"],
            "sha256": sha256(&self.bytes),
            "size": self.bytes.len(),
            "url": "https://example.com/module.wmod",
            "manifestSha256": sha256(&self.manifest),
            "sdkRange": m["sdkRange"],
            "coreRange": m["coreRange"],
            "platforms": m["platforms"],
            "permissions": permissions,
            "publishedAt": "2026-12-01T00:00:00Z",
            "sourceRevision": "0".repeat(40),
        })
    }
}

pub fn module(id: &str, publisher: &str, releases: Vec<Value>) -> Value {
    json!({
        "id": id,
        "publisher": publisher,
        "category": "tools",
        "tags": [],
        "firstPublishedAt": "2026-12-01T00:00:00Z",
        "updatedAt": "2026-12-01T00:00:00Z",
        "releases": releases,
    })
}

/// A registry with one root key and one catalog key.
pub struct Registry {
    pub root_key: Key,
    pub catalog_key: Key,
}

impl Registry {
    pub fn new() -> Self {
        Self {
            root_key: Key::new(),
            catalog_key: Key::new(),
        }
    }

    pub fn root(&self) -> Vec<u8> {
        let payload = root_payload(1, (&[&self.root_key], 1), (&[&self.catalog_key], 1));
        sign(ROOT, &payload, &[&self.root_key])
    }

    pub fn catalog(&self, payload: &Value) -> Vec<u8> {
        sign(CATALOG, payload, &[&self.catalog_key])
    }

    /// A trust store in `dir` holding a catalog that lists `packages`.
    pub fn trust(&self, dir: &Path, version: u64, packages: &[&Package]) -> TrustStore {
        let mut modules: Vec<Value> = Vec::new();
        for package in packages {
            let name = package.spec.module();
            let publisher = package.spec.manifest["publisher"].as_str().unwrap();
            match modules.iter_mut().find(|m| m["id"] == name) {
                Some(m) => m["releases"]
                    .as_array_mut()
                    .unwrap()
                    .push(package.release()),
                None => modules.push(module(name, publisher, vec![package.release()])),
            }
        }
        let mut trust = TrustStore::open(dir, &self.root()).unwrap();
        let catalog = self.catalog(&catalog_payload(version, modules, vec![]));
        trust.update_catalog(&catalog, now()).unwrap();
        trust
    }

    /// A trust store that offers `package`, and the authorization from it.
    pub fn offer(&self, package: &Package) -> Offer {
        let dir = tempfile::tempdir().unwrap();
        let trust = self.trust(dir.path(), 1, &[package]);
        let release = authorize(&trust, package);
        Offer {
            release,
            trust,
            _dir: dir,
        }
    }
}

pub struct Offer {
    pub release: Authorized,
    pub trust: TrustStore,
    _dir: tempfile::TempDir,
}

pub fn authorize(trust: &TrustStore, package: &Package) -> Authorized {
    trust
        .authorize(
            &id(package.spec.module()),
            &package.spec.version().parse().unwrap(),
            &environment(),
            now(),
        )
        .unwrap()
}

/// Keeps one text file of "module data" and snapshots it as the contract of
/// [`Migration`] requires.
pub struct Data;

pub const STATE: &str = "state.txt";
pub const SNAPSHOT: &str = "snapshot";

fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("new");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    crate::fsutil::rename(&temporary, path)
}

impl Migration for Data {
    fn holds_data(&mut self, _: &ModuleId) -> io::Result<bool> {
        Ok(false)
    }
    fn erase(&mut self, _: &ModuleId) -> io::Result<()> {
        Ok(())
    }
    fn list(&mut self, _: &ModuleId, data_dir: &Path) -> io::Result<Vec<u64>> {
        let entries = match fs::read_dir(data_dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut found = Vec::new();
        for entry in entries {
            let name = entry?.file_name().into_string().unwrap_or_default();
            // A half-written `.new` file does not parse as a number.
            let number = name
                .strip_prefix(SNAPSHOT)
                .and_then(|n| n.strip_prefix('-'));
            found.extend(number.and_then(|n| n.parse::<u64>().ok()));
        }
        Ok(found)
    }

    fn preserve(&mut self, step: &MigrationStep) -> io::Result<()> {
        let old = fs::read_to_string(step.data_dir.join(STATE)).unwrap_or_default();
        replace(&snapshot(step), old.as_bytes())
    }

    fn migrate(&mut self, step: &MigrationStep) -> io::Result<()> {
        let state = step.data_dir.join(STATE);
        self.preserve(step)?;
        fs::write(&state, "half-migrated")?;
        failpoint("hook.mid-migrate")?;
        let DataVersion::Known { version, schema } = &step.to else {
            return Err(io::Error::other("a migration has a target"));
        };
        replace(&state, format!("{version} {schema}").as_bytes())
    }

    fn restore(&mut self, step: &MigrationStep) -> io::Result<()> {
        match fs::read(snapshot(step)) {
            // There was no state before.
            Ok(old) if old.is_empty() => crate::fsutil::remove_file(&step.data_dir.join(STATE)),
            Ok(old) => replace(&step.data_dir.join(STATE), &old),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn discard(&mut self, step: &MigrationStep) -> io::Result<()> {
        crate::fsutil::remove_file(&snapshot(step))
    }
}

fn snapshot(step: &MigrationStep) -> std::path::PathBuf {
    step.data_dir.join(format!("{SNAPSHOT}-{}", step.snapshot))
}

/// [`Data`] with the chosen methods failing for good.
#[derive(Default)]
pub struct Broken {
    pub preserve: bool,
    pub migrate: bool,
    pub restore: bool,
    pub discard: bool,
    pub list: bool,
}

impl Migration for Broken {
    fn holds_data(&mut self, _: &ModuleId) -> io::Result<bool> {
        Ok(false)
    }
    fn erase(&mut self, _: &ModuleId) -> io::Result<()> {
        Ok(())
    }
    fn list(&mut self, module: &ModuleId, data_dir: &Path) -> io::Result<Vec<u64>> {
        if self.list {
            return Err(io::Error::other("cannot list the snapshots"));
        }
        Data.list(module, data_dir)
    }
    fn preserve(&mut self, step: &MigrationStep) -> io::Result<()> {
        if self.preserve {
            return Err(io::Error::other("cannot read the data"));
        }
        Data.preserve(step)
    }
    fn migrate(&mut self, step: &MigrationStep) -> io::Result<()> {
        Data.migrate(step)?;
        if self.migrate {
            return Err(io::Error::other("cannot finish migrating"));
        }
        Ok(())
    }
    fn restore(&mut self, step: &MigrationStep) -> io::Result<()> {
        if self.restore {
            return Err(io::Error::other("cannot read the snapshot"));
        }
        Data.restore(step)
    }
    fn discard(&mut self, step: &MigrationStep) -> io::Result<()> {
        if self.discard {
            return Err(io::Error::other("cannot remove the snapshot"));
        }
        Data.discard(step)
    }
}

/// Snapshots held outside the data folder, as a database would.
pub struct External {
    pub dir: std::path::PathBuf,
    pub discard: bool,
    pub list: bool,
}

impl External {
    fn path(&self, step: &MigrationStep) -> std::path::PathBuf {
        self.dir.join(step.snapshot.to_string())
    }
}

impl Migration for External {
    fn holds_data(&mut self, _: &ModuleId) -> io::Result<bool> {
        Ok(false)
    }
    fn erase(&mut self, _: &ModuleId) -> io::Result<()> {
        Ok(())
    }
    fn list(&mut self, _: &ModuleId, _: &Path) -> io::Result<Vec<u64>> {
        if self.list {
            return Err(io::Error::other("cannot list the snapshots"));
        }
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let name = entry?.file_name().into_string().unwrap_or_default();
            found.extend(name.parse::<u64>().ok());
        }
        Ok(found)
    }
    fn preserve(&mut self, step: &MigrationStep) -> io::Result<()> {
        let old = fs::read_to_string(step.data_dir.join(STATE)).unwrap_or_default();
        fs::write(self.path(step), old)
    }
    fn migrate(&mut self, step: &MigrationStep) -> io::Result<()> {
        self.preserve(step)?;
        fs::write(step.data_dir.join(STATE), "private user data")
    }
    fn restore(&mut self, step: &MigrationStep) -> io::Result<()> {
        match fs::read_to_string(self.path(step)) {
            Ok(old) if old.is_empty() => crate::fsutil::remove_file(&step.data_dir.join(STATE)),
            Ok(old) => fs::write(step.data_dir.join(STATE), old),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
    fn discard(&mut self, step: &MigrationStep) -> io::Result<()> {
        if self.discard {
            return Err(io::Error::other("cannot remove the snapshot"));
        }
        crate::fsutil::remove_file(&self.path(step))
    }
}

/// The content of every snapshot in a data folder, oldest number first.
pub fn snapshots(data_dir: &Path) -> Vec<String> {
    let mut found: Vec<(u64, String)> = fs::read_dir(data_dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let number = name
                .strip_prefix(SNAPSHOT)?
                .strip_prefix('-')?
                .parse()
                .ok()?;
            Some((number, fs::read_to_string(entry.path()).unwrap_or_default()))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, content)| content).collect()
}

/// One ZIP entry, with every header field open to abuse.
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub local_name: Option<String>,
    pub data: Vec<u8>,
    pub method: u16,
    pub flags: u16,
    /// Value of the external attributes field.
    pub attributes: u32,
    pub declared_size: Option<u32>,
    pub crc: Option<u32>,
    pub extra: Vec<u8>,
}

impl Entry {
    pub fn new(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.into(),
            local_name: None,
            data: data.to_vec(),
            method: 0,
            flags: 0,
            attributes: 0,
            declared_size: None,
            crc: None,
            extra: Vec::new(),
        }
    }

    pub fn deflated(mut self) -> Self {
        self.method = 8;
        self
    }
}

pub fn zip(entries: &[Entry]) -> Vec<u8> {
    fn put(out: &mut Vec<u8>, fields: &[(usize, u32)]) {
        for (width, value) in fields {
            out.extend_from_slice(&value.to_le_bytes()[..*width]);
        }
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let mut crc = Crc::new();
        crc.update(&entry.data);
        let crc = entry.crc.unwrap_or(crc.sum());
        let packed = if entry.method == 8 {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&entry.data).unwrap();
            encoder.finish().unwrap()
        } else {
            entry.data.clone()
        };
        let size = entry.declared_size.unwrap_or(entry.data.len() as u32);
        let described = entry.flags & 8 != 0;
        let (local_crc, local_packed, local_size) = if described {
            (0, 0, 0)
        } else {
            (crc, packed.len() as u32, size)
        };
        let offset = out.len() as u32;
        let local_name = entry.local_name.as_ref().unwrap_or(&entry.name);
        put(
            &mut out,
            &[(4, 0x0403_4b50), (2, 20), (2, entry.flags.into())],
        );
        put(
            &mut out,
            &[(2, entry.method.into()), (4, 0), (4, local_crc)],
        );
        put(&mut out, &[(4, local_packed), (4, local_size)]);
        put(&mut out, &[(2, local_name.len() as u32), (2, 0)]);
        out.extend_from_slice(local_name.as_bytes());
        out.extend_from_slice(&packed);
        if described {
            put(&mut out, &[(4, 0x0807_4b50), (4, crc)]);
            put(&mut out, &[(4, packed.len() as u32), (4, size)]);
        }
        put(&mut central, &[(4, 0x0201_4b50), (2, 0x0314), (2, 20)]);
        put(
            &mut central,
            &[(2, entry.flags.into()), (2, entry.method.into())],
        );
        put(
            &mut central,
            &[(4, 0), (4, crc), (4, packed.len() as u32), (4, size)],
        );
        put(&mut central, &[(2, entry.name.len() as u32)]);
        put(
            &mut central,
            &[(2, entry.extra.len() as u32), (2, 0), (2, 0), (2, 0)],
        );
        put(&mut central, &[(4, entry.attributes), (4, offset)]);
        central.extend_from_slice(entry.name.as_bytes());
        central.extend_from_slice(&entry.extra);
    }
    let start = out.len() as u32;
    let count = entries.len() as u32;
    let size = central.len() as u32;
    out.extend(central);
    put(&mut out, &[(4, 0x0605_4b50), (2, 0), (2, 0), (2, count)]);
    put(&mut out, &[(2, count), (4, size), (4, start), (2, 0)]);
    out
}
