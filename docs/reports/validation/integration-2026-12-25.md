# Integration of the open pull requests, 2026-12-25

This is the state of the evening before the branches were pushed. `main` was not touched and nothing was merged. The addendum at the end has what CI said later.

## Order

| Repository | Order | Waits for |
|---|---|---|
| qne | 18 → 19 → `feat/wp-02-job-scale` | ADR-0012 |
| qne | 20 → `feat/wp-03-module-cli` | - |
| qne | 21 | - |
| qne | `feat/wp-05-contrast` | - |
| qne | `test/wp-02-migration-crash` | - |
| qne | 17 | ADR-0011 |
| qore | 1 and 2 → 3 → `feat/wp-04-ts-sdk` | Qore's ADR-0003 |
| qne-registry | 1 and 2 → 3 → 4 → vendor the vectors again from `main` of qne | 21 in `main` |

The five rows of qne without 17 do not depend on each other. The only conflict was the text of [STATUS.md](../../work-packages/STATUS.md), between 17 and 18.

## Candidates

| Branch | Commit | Content |
|---|---|---|
| qne `integration/candidate-a` | `a211d8b` | `85c2e70` (main), 18, 19, 20, 21 and the local branches |
| qne `integration/candidate-b` | `a03f4a5` | A and 17 |
| qne-registry `integration/candidate` | `7773d21` | 1 to 4 and the trust vectors of qne `3d5210f` |
| qore `feat/wp-04-ts-sdk` | `fccc0e7` | 1 to 3 and the TypeScript SDK; no candidate of its own, because the branches are in one line |

## Local branches

| Branch | Commit | Content |
|---|---|---|
| qne `feat/wp-02-job-scale` | `98c67c2` | cost of a job independent of the backlog, limit of open jobs, crash and full-disk tests |
| qne `feat/wp-03-module-cli` | `bbe5768` | `qne-module create` and `check` |
| qne `feat/wp-05-contrast` | `23a9bbe` | visible borders of controls, contrast test |
| qne `test/wp-02-migration-crash` | `da22e6b` | a test that kills the process at 18 points of a migration; not in the candidates, but on the branch of this report |
| qne `test/wp-00-trust-vectors` | `3d5210f` | pull request 21 and one commit that is not pushed: a vector got a better name |
| qore `feat/wp-04-ts-sdk` | `fccc0e7` | no wrong executions left in the corpus; TypeScript SDK |

## Results

Windows 11, offline, other work running on the same computer.

qne `integration/candidate-b` at `a03f4a5`:

| Command | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --offline --workspace --all-targets --locked -- -D warnings`, and `-p qne-desktop --features dev-modules` | clean |
| `cargo test --offline --workspace --locked --no-fail-fast` | 279 passed, 0 failed, 6 ignored |
| `pnpm check`, `pnpm test`, `pnpm build` | clean, 57 passed, built |
| `isolation.mjs` with a release build | 14 scenarios passed; the clipboard itself is only tested on CI |
| `packages.mjs` | 10 scenarios passed |
| `smoke.mjs` | passed |
| A module written by `qne-module create`, in the real window (a script that is not in the repository) | starts, shows Turkish, reacts to a click, has its style sheet |

Candidate A was not built alone: it is contained in B.

qne-registry `7773d21`: `tsc`, `lint-workflows.js` and `validate.js` clean, `node --test` 96 passed.

qore `fccc0e7`: clippy clean, no failure in `cargo test --workspace --locked`, 15 SDK tests passed against the real engine, corpus: 0 wrong executions, and 71/72, 96/98, 244/250, 158/158 and 73/87 as expected.

qne `da22e6b`: the new test passed, clippy of `qne-storage` clean. With a commit after each migration put in on purpose it failed.

## Reviews

A separate AI agent reviewed the local branches, 21 and the last fixes of 19, 20 and registry 4, reading only. This is no human security review.

| Severity | Finding | State |
|---|---|---|
| Critical, high | none | |
| Medium | A full job queue used up attempts within minutes, so that events were lost to the dead letters | fixed |
| Medium | The first fix of that repeated jobs for ever when they can only end by adding others | fixed: slow attempts, then a failure that the user can resume |
| Medium | "the note" and "bir not" still opened a page in Qore | fixed |
| Medium | `qne-module check` accepted an entry page that Qne does not serve | fixed |
| Minor | Two gaps in the SDK of Qore: an answer to an older question, a change while another is awaited | fixed |
| Minor | `authorize` is asked before the last checks | documented: what it depends on belongs into the context |
| Minor | Tests that proved less than their names, a misleading vector name, false alarms of the module check | fixed |

The last fixes, `98c67c2` and `bbe5768`, and `23a9bbe` and `da22e6b` were not reviewed.

Accepted or known before: external effects can happen more than once; events for removed modules wait for ever; a removed job key can run again, so nothing is removed until the owner decides.

## Not verified

- No CI on any local commit, and the CI job for the SDK of Qore has never run.
- The clipboard scenario runs only on CI.
- The rule for plain names in Qore was written after seeing the failing cases, so the corpus does not prove that it generalises.
- The backlog numbers are one run each on a busy computer.
- How the new borders look was not judged by a person; screen readers were not tried.

## Addendum, 2026-12-26: CI

The owner allowed one push of each branch. The candidates were not pushed under their own names; the branch of this report contains candidate B and pull request 25.

| Pull request | Commit | CI |
|---|---|---|
| [qne 21](https://github.com/kaiwen-technologies/qne/pull/21) | `3d5210f` | passed |
| [qne 22](https://github.com/kaiwen-technologies/qne/pull/22), `feat/wp-02-job-scale` | `98c67c2` | passed |
| [qne 23](https://github.com/kaiwen-technologies/qne/pull/23), `feat/wp-03-module-cli` | `bbe5768` | passed |
| [qne 24](https://github.com/kaiwen-technologies/qne/pull/24), `feat/wp-05-contrast` | `23a9bbe` | passed |
| [qne 25](https://github.com/kaiwen-technologies/qne/pull/25), `test/wp-02-migration-crash` | `da22e6b` | failed: `keyboard: refocus: the focus stays with Qne` |
| [qore 4](https://github.com/kaiwen-technologies/qore/pull/4), `feat/wp-04-ts-sdk` | `fccc0e7` | passed, also the new job `packages` |

The failure is a fault of the app, not of 25. A module that F6 has hidden, and that asks for the focus every 10 ms, got it once a second. Measured on Windows 11 inside the module, it held the focus for 56 to 110 ms each time. The old test looked once and usually missed it. On the local branch `fix/wp-03-hidden-focus` the module never saw the focus in 12 tries of 3 s, and the longer test fails without the fix. A second measurement under heavy load did not finish, because the module's frame was not found in time; that also happened with the old build.

## Addendum, 2026-12-27

- That fix became [qne 27](https://github.com/kaiwen-technologies/qne/pull/27). An AI agent reviewed it, CI passed, and it was merged with the owner's approval (`8ae29bc`). Pull request 25 then passed in its third run.
- The paragraph above judged by where the page says that the focus is. That was not enough: the keys can go to the hidden module all the same. [WP-03](../../work-packages/WP-03.md) has the measurement and the repair, which was merged as [qne 28](https://github.com/kaiwen-technologies/qne/pull/28) (`f4dfcff`).
