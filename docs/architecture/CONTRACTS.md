# Cross-repository contracts

| Contract | Producer | Consumers | Location |
|---|---|---|---|
| Module manifest v1 (draft) | qne | qne, qne-registry, module CLI | `schemas/module-manifest.v1.schema.json`, `fixtures/manifests/` |
| Listing, publisher, catalog v1 (draft) | qne-registry | qne | `qne-registry/schemas/` |
| Signed envelope | qne-registry CI | qne | [ADR-0003](../adr/0003-signed-metadata-and-package-trust.md) |
| Root and catalog payloads, trust vectors | qne (vectors), qne-registry CI (metadata) | qne, qne-registry | [ADR-0003](../adr/0003-signed-metadata-and-package-trust.md), [ADR-0006](../adr/0006-package-trust-and-install.md), `fixtures/trust/` |
| Semantic registration and resolution | qore | qne adapter | `qore/packages/contracts/` |

## Rules

- A contract has one owning repository. A consumer that needs a copy vendors it with the source commit and SHA-256, and its CI fails when they do not match.
- Conformance fixtures travel with the contract. Producer and consumer both run them.
- After a contract leaves draft, a breaking change needs a new schema version and an ADR.
- Local development may use path overrides. Release builds use a published version or an immutable commit.
- Merge order: the contract's owner first, then consumers with an updated pin.
