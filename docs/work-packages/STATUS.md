# Work-package status

The single source of truth for progress. States: not started, in progress, blocked, evidence recorded, closed. Only the owner closes a work package or gate.

Last updated: 2026-12-27.

## Pull requests

| Repository | In `main` | Open |
|---|---|---|
| qne | 1, 2, 4, 6 to [16](https://github.com/kaiwen-technologies/qne/pull/16), [27](https://github.com/kaiwen-technologies/qne/pull/27) and [28](https://github.com/kaiwen-technologies/qne/pull/28) | see below. 3 and 5 were closed without merging, because 6 contains them |
| qore | none | see below |
| qne-registry | none | see below |

The state of `main` is on its [CI page](https://github.com/kaiwen-technologies/qne/actions?query=branch%3Amain). Nothing is released.

## Work packages

| WP | State | Notes |
|---|---|---|
| WP-00 | in progress | [WP-00](WP-00.md). ADR-0003 to ADR-0010 accepted by the owner by 2026-12-25; ADR-0011 to ADR-0013 are proposed |
| WP-01 | in progress | [WP-01](WP-01.md). Desktop base and CI work; dependencies checked once by hand; installer, signing and SBOM are not started |
| WP-02 | in progress | [WP-02](WP-02.md). Theme and language are saved; the library can run jobs (ADR-0012, proposed); modules can store data in a profile for development (ADR-0013, proposed). A release opens no profile, and jobs are not connected to the app |
| WP-03 | in progress | [WP-03](WP-03.md). The app installs, updates, runs and removes signed test modules; modules can use the theme, language, clipboard and network (ADR-0008, ADR-0009). Downloads work with a local test server (ADR-0011, proposed). Real modules wait for the root key, module storage for the passphrase rule |
| WP-04 | in progress | Resolver, host contract (Qore's ADR-0003, proposed) and a TypeScript SDK exist as drafts in the Qore repository. Not connected to Qne |
| WP-05 | in progress | [WP-05](WP-05.md). The network permission and access history of modules; visible borders of controls; a command palette |
| WP-06 | blocked | Real models need the owner's download approval. Model-free interfaces are not started |
| WP-07 to WP-09 | not started | |

## Gates

No gate is closed. "Reviewed" means a separate AI agent reviewed the code; no human security review has taken place.

| Gate | State | Evidence | Remaining |
|---|---|---|---|
| G01 | evidence recorded | [Isolation report](../reports/validation/module-isolation-2026-12-24.md), [ADR-0007](../adr/0007-module-isolation.md), [WP-03](WP-03.md): automated attack suite | DNS and GPU abuse untested; hot update in the app |
| G02 | in progress | [Storage report](../reports/validation/storage-2026-12-24.md), [ADR-0004](../adr/0004-encrypted-storage-and-key-recovery.md) | Two review rounds fixed; the final crash-safe publication change was read by the lead agent only. A kill during a migration is tested in pull request 25. Power loss, full disk, kills in the middle of a copy; passphrase policy and change |
| G03 | in progress | [Package trust report](../reports/validation/package-trust-2026-12-24.md), [ADR-0006](../adr/0006-package-trust-and-install.md) | The final AI recheck found nothing that blocks merging; a module whose data hook keeps failing in `discard` or `list` has no way out; a signed way to lift a revocation; fuzzing, power loss, concurrent processes |
| G04 | in progress | Registry pull request 2: validators and a separate signing step | Upload, SBOM and provenance; the plan may not enforce branch and environment protection |
| G05 | in progress | Both sample modules packed by the registry install in the package manager; a tampered one is refused | Store display fields missing from the catalog contract |
| G06 | in progress | [Jobs report](../reports/validation/jobs-2026-12-24.md), [ADR-0005](../adr/0005-durable-jobs-and-outbox.md) | How long finished jobs are kept; fencing of external effects is left to handlers |
| G07 | in progress | Process-tree meter and first numbers in the isolation and WP-01 reports | Clean-machine baseline, soak and scale runs. The 100 MB background target is at risk: 5 modules used 130 MB |
| G08 | in progress | Qore pull request 2: rule-based results only | No wrong execution in the author's own corpus since a rule that was written after seeing the four cases; a larger corpus from other people; embedding accuracy is blocked on model approval |
| G09 | blocked | - | Model download approval |
| G10-G13 | not started | - | Not WP-00 blockers |
| G14 | deferred | - | Mobile and Company |

## Combined check

`feat/wp-05-palette`, all Qne branches together, Windows 11, 2026-12-27, no CI:

| Command | Result |
|---|---|
| `cargo fmt --all --check`; clippy of the workspace, and of the app with `dev-modules` | clean |
| All Rust tests, from a clean state | 298 passed, 8 ignored. One of those, a download of a few hundred bytes from GitHub, passed by name |
| `pnpm check`, `pnpm test` | clean, 69 passed |
| `isolation.mjs`, `packages.mjs` | 15 and 11 scenarios passed. After the last fix only `attacks` and `storage` ran again |
| Release build and `smoke.mjs` | passed |

An earlier run that day did not count: a target folder shared between worktrees had left an old `qne-core` in use. Clean the packages of Qne before relying on a shared one.

CI on Windows for the code of pull request 15 (`c5fb20e`), 2026-12-24: format, lints, 225 Rust tests, 37 frontend tests, 14 isolation and 6 package scenarios, and the smoke test passed. Four Rust tests did not run: two crash-test child processes, a fixture generator, and one that reaches example.com and passed by hand at `7b28165`.

Before the merges, all five Qne branches merged locally (`feat/wp-00-integration`, `29c279f`), Windows 11, 2026-12-24:

| Command | Result |
|---|---|
| `cargo test --workspace --locked` | 155 passed, 3 ignored (two crash-test child processes and a fixture generator) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean |
| `cargo fmt --all --check` | clean |
| `pnpm check`, `pnpm test` (at `d70c0aa`; frontend unchanged since) | clean, 5 passed |
| Release build and `smoke.mjs` | passed |

## Open pull requests and local branches, 2026-12-27

All are drafts, and none may be merged without the owner. "Reviewed" means by a separate AI agent. The [integration report](../reports/validation/integration-2026-12-25.md) has the order, the local candidates and their results.

| Pull request | Content | CI passed at | Waits for |
|---|---|---|---|
| [qne 17](https://github.com/kaiwen-technologies/qne/pull/17) | Module downloads | `900f782` | ADR-0011 |
| [qne 18](https://github.com/kaiwen-technologies/qne/pull/18) | Job workers | `d1f28ad` | ADR-0012 |
| [qne 19](https://github.com/kaiwen-technologies/qne/pull/19) | Removing finished jobs, on top of 18 | `0f05036` | 18 |
| [qne 20](https://github.com/kaiwen-technologies/qne/pull/20) | Types of the module interface | `54a7777` | merge approval |
| [qne 21](https://github.com/kaiwen-technologies/qne/pull/21) | Trust vectors for rules beyond the schema | `3d5210f` | merge approval |
| [qne 22](https://github.com/kaiwen-technologies/qne/pull/22) | Jobs: cost independent of the backlog, limit, crash tests, on top of 19 | `98c67c2` | 19 |
| [qne 23](https://github.com/kaiwen-technologies/qne/pull/23) | Creating and checking a module, on top of 20 | `bbe5768` | 20 |
| [qne 24](https://github.com/kaiwen-technologies/qne/pull/24) | Visible borders of controls | `23a9bbe` | merge approval |
| [qne 25](https://github.com/kaiwen-technologies/qne/pull/25) | Kill during a migration | `da22e6b`, in the third run | merge approval |
| [qore 1](https://github.com/kaiwen-technologies/qore/pull/1), [2](https://github.com/kaiwen-technologies/qore/pull/2) | Base and resolver | 2: `ff488ea`; 1 is red alone | merge approval |
| [qore 3](https://github.com/kaiwen-technologies/qore/pull/3) | Host contract, on top of 2 | `91dcdbe` | Qore's ADR-0003 |
| [qore 4](https://github.com/kaiwen-technologies/qore/pull/4) | TypeScript SDK, on top of 3 | `fccc0e7` | 3 |
| [registry 1](https://github.com/kaiwen-technologies/qne-registry/pull/1), [2](https://github.com/kaiwen-technologies/qne-registry/pull/2) | Base, validators and signing step | `a8c6b51`, `5f2a00c` | merge approval |
| [registry 3](https://github.com/kaiwen-technologies/qne-registry/pull/3) | Release check like in the app, on top of 2 | `e3e9cda` | 2 |
| [registry 4](https://github.com/kaiwen-technologies/qne-registry/pull/4) | SBOM and provenance, unsigned, on top of 3 | `52bdc08` | 3 |

Pull request 25 failed twice because of a fault that was in `main`, and passed once 27 had repaired what the test looked at.

27 was not enough. It judged by where the page says that the focus is, but the browser can send the keys elsewhere: a hidden hostile module still received everything that the user typed into Qne ([WP-03](WP-03.md)). [qne 28](https://github.com/kaiwen-technologies/qne/pull/28) repaired this and was merged with the owner's approval; CI passed on the pull request and on `main` (`f4dfcff`). Only modules that a developer loads could do it, because a release lists none.

`feat/wp-05-palette`, on top of 26 and the repair, has the command palette, module storage (ADR-0013), a check of GitHub's download server and this text. Its pull request goes against the branch of 26 and shows its CI.

## Owner decisions

1. Recovery passphrase: required at profile creation or optional, and its minimum length.
2. The first registry publisher entry, which needs the owner's numeric GitHub ID.
3. Branch and environment protection for private repositories (GitHub plan).
4. The root signing key ceremony, before the app can install real modules.
5. Public distribution of third-party community modules. Accepting ADR-0009 does not approve it.
6. How long finished jobs and events are kept (ADR-0012 proposes 30 days).
7. ADR-0011, ADR-0012, ADR-0013 and Qore's ADR-0003.
8. Merging `feat/wp-05-palette`, after 26 and what 26 waits for.
9. Whether `diag/flood-on-ci`, a branch with 9 diagnostic commits, may be deleted.
10. Later: license, model downloads.
