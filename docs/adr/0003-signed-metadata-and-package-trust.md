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
- Each release lists `sha256`, `size` and `url`. A `.wmod` is a ZIP with `manifest.json` at its root; its digest covers the whole file.
- Private keys never exist in any repository, client or build runner. Tests generate keys at run time.

## Consequences

Offline clients cannot learn of new revocations; the UI must show catalog age. Post-quantum signatures can be added as a new key type without changing the envelope.
