# ADR-0002: Module identity and manifest contract

Status: Accepted. Date: 2026-12-24.

## Context

The specification gives illustrative manifests (sections 4, 23, 24.1, 40, 50, 51) that differ in detail, for example `fitness` and `official.fitness`. The host, the registry and Qore need one contract.

## Decision

- A module ID is lowercase, dot-separated, with at least two segments, each matching `[a-z][a-z0-9-]*`, at most 128 characters: `official.fitness`.
- Every contributed ID starts with the module ID: `official.fitness.workout.start`. Ownership is therefore checkable without a lookup, and two modules cannot collide.
- The `official.` namespace is reserved. Who may use it is decided by trusted registry metadata, never by the manifest.
- `schemas/module-manifest.v1.schema.json` checks structure. `qne-core` also checks rules JSON Schema cannot express: ownership prefixes, duplicates, references, version ranges, permission and tier rules.
- Unknown fields are rejected, so a typo in a permission or risk field fails loudly rather than being ignored.
- Actions with `high` or `critical` risk must require confirmation. The host enforces this again at execution.
- v1 covers routes, actions and widgets. The other contribution points in section 51 are added when their host service exists. They are planned, not dropped.
- `fixtures/manifests` holds shared conformance cases that every implementation must agree on.

## Consequences

Adding a field is a breaking change for older hosts, which reject it. `schemaVersion` and `coreRange` exist to manage that. v1 stays a draft until WP-03 proves it with two real modules.
