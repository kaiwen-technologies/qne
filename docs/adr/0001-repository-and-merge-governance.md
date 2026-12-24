# ADR-0001: Repository and merge governance

Status: Accepted. Date: 2026-12-24.

## Context

Three empty private repositories exist under an organization on the GitHub Free plan. That plan does not enforce branch protection on private repositories. Specification section 62 permits equivalent manual control.

## Decision

- One baseline commit was pushed directly to each `main` so that pull requests have a base. Everything after it goes through a branch and a draft PR.
- Stacked PRs are used when work depends on an unmerged contract. Each PR names its base and merge order.
- Merging, releasing, changing visibility and choosing a license are reserved for the owner.
- No LICENSE file is added. Rust crates set `publish = false` and npm packages set `private: true` until a license is chosen.

## Consequences

`main` is protected by discipline, not by the server. Revisit when the plan or visibility changes; server-side protection is required before the registry accepts outside contributions.
