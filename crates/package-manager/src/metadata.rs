//! The signed root and catalog payloads. The registry produces them, so every
//! rule here is part of a cross-repository contract.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    fmt,
    marker::PhantomData,
    time::SystemTime,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::VerifyingKey;
use qne_core::{
    ModuleId,
    manifest::{PermissionRequest, Platform},
};
use semver::{Version, VersionReq};
use serde::{Deserialize, Deserializer, Serialize, de};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{TrustError, envelope::key_id};

/// Largest integer that every JSON implementation reads exactly.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// An RFC 3339 UTC time that ends in `Z`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Timestamp(OffsetDateTime);

impl Timestamp {
    /// Whether this moment has been reached at `now`.
    pub fn is_reached(&self, now: SystemTime) -> bool {
        OffsetDateTime::from(now) >= self.0
    }
}

impl From<Timestamp> for String {
    fn from(value: Timestamp) -> Self {
        // Parsed from RFC 3339, so it can be written as RFC 3339.
        value.0.format(&Rfc3339).unwrap_or_default()
    }
}

impl TryFrom<String> for Timestamp {
    type Error = String;
    fn try_from(value: String) -> Result<Self, String> {
        if !value.ends_with('Z') || value.as_bytes().get(10) != Some(&b'T') {
            return Err(format!("{value:?} is not an RFC 3339 UTC time ending in Z"));
        }
        OffsetDateTime::parse(&value, &Rfc3339)
            .map(Self)
            .map_err(|e| format!("{value:?}: {e}"))
    }
}

/// A JSON object in which a repeated key is an error rather than "last wins".
pub(crate) fn unique_map<'de, D, V>(deserializer: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Visitor<V>(PhantomData<V>);
    impl<'de, V: Deserialize<'de>> de::Visitor<'de> for Visitor<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object with distinct keys")
        }
        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, V>()? {
                if out.insert(key, value).is_some() {
                    return Err(de::Error::custom("duplicate key"));
                }
            }
            Ok(out)
        }
    }
    deserializer.deserialize_map(Visitor(PhantomData))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RootWire {
    schema_version: u32,
    version: u64,
    expires_at: Timestamp,
    #[serde(deserialize_with = "unique_map")]
    keys: BTreeMap<String, KeyWire>,
    roles: RolesWire,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeyWire {
    algorithm: String,
    public_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RolesWire {
    root: RoleWire,
    catalog: RoleWire,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoleWire {
    key_ids: Vec<String>,
    threshold: usize,
}

pub(crate) struct Role {
    pub key_ids: BTreeSet<String>,
    pub threshold: usize,
}

pub(crate) struct Root {
    pub version: u64,
    pub expires_at: Timestamp,
    pub keys: BTreeMap<String, VerifyingKey>,
    pub root: Role,
    pub catalog: Role,
}

impl Root {
    pub fn parse(payload: &[u8]) -> Result<Self, TrustError> {
        let wire: RootWire = serde_json::from_slice(payload).map_err(TrustError::malformed)?;
        check_header(wire.schema_version, wire.version)?;
        let mut keys = BTreeMap::new();
        for (id, key) in wire.keys {
            if key.algorithm != "ed25519" {
                return Err(invalid("unsupported key algorithm"));
            }
            let bytes: [u8; 32] = STANDARD
                .decode(&key.public_key)
                .ok()
                .and_then(|b| b.try_into().ok())
                .ok_or_else(|| invalid("public key is not 32 base64 bytes"))?;
            // Tying the id to the key stops one key appearing under two ids.
            if id != key_id(&bytes) {
                return Err(invalid("keyid is not the SHA-256 of its public key"));
            }
            let key = VerifyingKey::from_bytes(&bytes).map_err(|_| invalid("bad public key"))?;
            if key.is_weak() {
                return Err(invalid("weak public key"));
            }
            keys.insert(id, key);
        }
        let role = |wire: RoleWire| {
            let count = wire.key_ids.len();
            let key_ids: BTreeSet<String> = wire.key_ids.into_iter().collect();
            if key_ids.len() != count {
                return Err(invalid("role lists a key twice"));
            }
            if !key_ids.iter().all(|id| keys.contains_key(id)) {
                return Err(invalid("role lists an unknown key"));
            }
            if wire.threshold == 0 || wire.threshold > key_ids.len() {
                return Err(invalid("threshold cannot be met"));
            }
            Ok(Role {
                key_ids,
                threshold: wire.threshold,
            })
        };
        Ok(Self {
            root: role(wire.roles.root)?,
            catalog: role(wire.roles.catalog)?,
            version: wire.version,
            expires_at: wire.expires_at,
            keys,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    pub schema_version: u32,
    pub version: u64,
    pub generated_at: Timestamp,
    pub expires_at: Timestamp,
    pub publishers: Vec<Publisher>,
    pub modules: Vec<Module>,
    pub revocations: Vec<Revocation>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Publisher {
    pub id: String,
    pub display_name: String,
    pub official: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Module {
    pub id: ModuleId,
    pub publisher: String,
    pub category: String,
    pub tags: Vec<String>,
    pub first_published_at: Timestamp,
    pub updated_at: Timestamp,
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Release {
    pub version: Version,
    pub sha256: String,
    pub size: u64,
    pub url: String,
    pub manifest_sha256: String,
    pub sdk_range: VersionReq,
    pub core_range: VersionReq,
    pub platforms: BTreeSet<Platform>,
    pub permissions: Vec<PermissionRequest>,
    pub published_at: Timestamp,
    pub source_revision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Revocation {
    pub module_id: ModuleId,
    pub versions: VersionReq,
    pub reason: String,
    pub revoked_at: Timestamp,
}

impl Catalog {
    pub(crate) fn parse(payload: &[u8]) -> Result<Self, TrustError> {
        let catalog: Self = serde_json::from_slice(payload).map_err(TrustError::malformed)?;
        check_header(catalog.schema_version, catalog.version)?;
        let mut publishers = BTreeSet::new();
        if !catalog.publishers.iter().all(|p| publishers.insert(&p.id)) {
            return Err(invalid("duplicate publisher"));
        }
        let mut modules = BTreeSet::new();
        for module in &catalog.modules {
            if !modules.insert(&module.id) {
                return Err(invalid("duplicate module"));
            }
            if !publishers.contains(&module.publisher) {
                return Err(invalid("module has an unknown publisher"));
            }
            for (index, release) in module.releases.iter().enumerate() {
                let same = |other: &Release| {
                    release.version.cmp_precedence(&other.version) == Ordering::Equal
                };
                if module.releases[..index].iter().any(same) {
                    return Err(invalid("duplicate release version"));
                }
                if !is_lower_hex(&release.sha256, 64)
                    || !is_lower_hex(&release.manifest_sha256, 64)
                    || !is_lower_hex(&release.source_revision, 40)
                {
                    return Err(invalid("digest or revision is not lowercase hex"));
                }
                if release.size > MAX_SAFE_INTEGER || !is_https_url(&release.url) {
                    return Err(invalid("release size or url is not acceptable"));
                }
            }
        }
        Ok(catalog)
    }

    pub fn module(&self, id: &ModuleId) -> Option<&Module> {
        self.modules.iter().find(|m| m.id == *id)
    }

    pub fn publisher(&self, id: &str) -> Option<&Publisher> {
        self.publishers.iter().find(|p| p.id == id)
    }

    /// Why this version is revoked, if it is.
    pub fn revocation(&self, id: &ModuleId, version: &Version) -> Option<&Revocation> {
        self.revocations.iter().find(|r| r.covers(id, version))
    }
}

impl Revocation {
    pub(crate) fn covers(&self, id: &ModuleId, version: &Version) -> bool {
        self.module_id == *id && self.versions.matches(version)
    }
}

pub(crate) fn invalid(reason: &str) -> TrustError {
    TrustError::Invalid(reason.into())
}

pub(crate) fn check_header(schema_version: u32, version: u64) -> Result<(), TrustError> {
    if schema_version != 1 {
        return Err(invalid("unsupported schemaVersion"));
    }
    if version == 0 || version > MAX_SAFE_INTEGER {
        return Err(invalid("version out of range"));
    }
    Ok(())
}

pub(crate) fn is_lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// HTTPS with a host and no credentials. The downloader still parses it itself.
pub(crate) fn is_https_url(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        !authority.is_empty()
            && !authority.contains('@')
            && url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
    })
}
