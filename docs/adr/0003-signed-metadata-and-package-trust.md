# ADR-0003: Signed metadata and package trust

Status: Accepted. Accepted by the owner on 2026-12-24. A human security review is still required before the first public release.

## Context

Sections 23, 39, 42, 46 and 56 require a signed catalog, publisher trust rooted in the core, key rotation, expiry, monotonic versions, revocation and immutable artifacts. Section 56 asks for a TUF-compatible client to be evaluated. Metadata is produced in Node (registry CI) and verified in Rust, so signing re-serialized JSON would be fragile.

## Options

1. Full TUF with an existing Rust client (`tough`). Strongest and best reviewed; needs repository tooling and four online or offline roles.
2. A small signed envelope over exact bytes, with TUF's key ideas: root role, thresholds, expiry, monotonic versions.
3. Hashes only. Rejected: a hash does not authenticate the publisher.

## Decision

Use option 2 for the spike, keeping field semantics close enough to TUF to move to option 1. Do not build it into a production trust system before that comparison is done.

- Envelope: DSSE (`payloadType`, base64 `payload`, `signatures[{keyid, sig}]`), signed over DSSE's pre-authentication encoding. No canonical JSON.
- Signatures: Ed25519, strict verification. `keyid` is the lowercase hex SHA-256 of the raw 32-byte public key.
- Payload types: `application/vnd.qne.root.v1+json`, `application/vnd.qne.catalog.v1+json`.
- Root lists keys and per-role thresholds. A new root must be exactly one version higher and signed by a threshold of both the old and the new root keys.
- The catalog has a strictly checked `version` and `expiresAt`. A lower version is rejected. The same version with different bytes is rejected. An expired catalog can be browsed but not used for new installs.
- **Replacing every catalog key resets the floor.** When a validated root update leaves no key of the previous catalog role in the new one, the accepted catalog and its version floor are forgotten. If any key survives, the floor and the content check stay, so a surviving key cannot bring back an older catalog; a cached catalog the new role would not accept stops being offered. **A compromise rotation must therefore replace every catalog key**, or a very high version published with the stolen one remains the floor. A retired key must never be brought back. The root version is never reset. The client keeps root, floor and catalog in one file replaced atomically.
- **Revocation is checked whenever something would start to run:** at authorization, again at installation against the catalog trusted then, before a rollback reactivates a version, and in update checks, planning and module health. **Accepted revocations are kept until every catalog key is replaced.** The client stores the union of accepted catalogs' revocations: they survive a later catalog of the same keys that omits them, expiry, an unreadable cache, restarts and a partial key replacement. After a validated root update (or an app update embedding a newer root) that leaves **no** previous catalog key, the old set stays in force until the first catalog of the new keys is accepted, whose list then replaces it. That is how clients recover from revocations forged with a stolen key. The trade-off: that first catalog must list every revocation still meant to hold, and whoever controls the root keys can lift revocations. "Every key replaced" is judged per root update, like the version floor. **Recovery from a compromised catalog key must therefore replace every catalog key in one root version:** two partial rotations never reset the revocations or the floor, even if together they replace all keys. An unconfirmed version that is revoked may be replaced by a newer one without giving up the rollback target. A cached catalog that cannot be read counts as absent.
- **Version ranges** (`sdkRange`, `coreRange`, `revocations[].versions`) use the syntax of Rust `semver`, restricted to comparators without wildcards or build metadata. A bare `1.2.3` means `^1.2.3`. **Published versions** are plain `x.y.z`. The registry enforces both. The client does not repeat these two checks: it never authorizes a prerelease and rejects two releases that differ only in build metadata.
- **Duplicate JSON keys** should be rejected. The client rejects them in envelopes, root, catalog and, at any depth, the module manifest.
- **Registry requirement: revocations are listed cumulatively.** Every catalog must list all revocations still meant to hold, not only new ones. A client that has a new root but has not yet accepted a catalog of its keys keeps the old set, but its next accepted catalog replaces it: if a new key is stolen before then, that catalog can leave a revocation out. A full list in every honest catalog limits this to clients that are only ever shown forged ones. The registry does **not** enforce this yet.
- **The kept set is limited** to the size of one catalog and never blocks a catalog. Revocations that do not fit are enforced while the current catalog lists them, but are not kept: a later catalog omitting them, or losing the cached catalog, lifts them. Replacing every catalog key empties a set filled by a stolen key.
- **Open: lifting one revocation** without replacing the catalog keys needs an explicit signed statement, which is a change to the contract with the registry and is not defined here.
- Each release lists `sha256`, `size` and `url`. A `.wmod` is a ZIP with `manifest.json` at its root; its digest covers the whole file.
- Private keys never exist in any repository, client or build runner. Tests generate keys at run time.

## Consequences

Offline clients cannot learn of new revocations; the UI must show catalog age. Post-quantum signatures can be added as a new key type without changing the envelope.
