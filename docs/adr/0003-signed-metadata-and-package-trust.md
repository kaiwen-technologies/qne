# ADR-0003: Signed metadata and package trust

Status: Proposed. Becomes Accepted when gate G03 has crash-injection and key-rotation evidence and a security review.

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
- **A new catalog role resets the floor** (TUF's rule). When a validated root update changes the catalog role's key set or threshold, the accepted catalog, its version floor and its content are forgotten; there is no catalog until one signed under the new role arrives. This is the recovery from a stolen catalog key that published a very high version. The root version is never reset. The client keeps root and catalog in one file replaced atomically, so no crash can apply one change without the other. A retired key must never be brought back: catalogs it signed would be acceptable again.
- **Revocation is checked whenever something would start to run:** at authorization, again at installation against the catalog trusted then, before a rollback reactivates a version, and in update checks, planning and module health. A known revocation holds after the catalog expires. A cached catalog that cannot be read counts as absent; the version floor is stored apart from it and stays.
- **Version ranges** (`sdkRange`, `coreRange`, `revocations[].versions`) use the syntax of Rust `semver`, restricted to comparators without wildcards or build metadata. A bare `1.2.3` means `^1.2.3`. **Published versions** are plain `x.y.z`. The registry enforces both. The client does not repeat these two checks: it never authorizes a prerelease and rejects two releases that differ only in build metadata.
- **Duplicate JSON keys** should be rejected. The client rejects them in envelopes, root and catalog.
- Each release lists `sha256`, `size` and `url`. A `.wmod` is a ZIP with `manifest.json` at its root; its digest covers the whole file.
- Private keys never exist in any repository, client or build runner. Tests generate keys at run time.

## Consequences

Offline clients cannot learn of new revocations; the UI must show catalog age. Post-quantum signatures can be added as a new key type without changing the envelope.
