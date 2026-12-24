# ADR-0006: Package verification, installation journal and the TUF question

Status: Proposed. Becomes Accepted together with ADR-0003 after a security review. Date: 2026-12-24.

## Context

ADR-0003 fixes the signed envelope. Gate G03 also needs a way to read untrusted archives, survive a crash during an update, and a decision on `tough`, the Rust TUF client, before a production trust system is built.

## Options

For archives: a general ZIP library, or a strict reader of a subset. For installation: a database transaction, or files with a journal. For trust: keep the ADR-0003 envelope, or move to TUF through `tough` 0.24.1.

## Decision

1. **Own reader for a ZIP subset** over `flate2`: stored or deflate, one disk, no ZIP64, no comments, entries that tile the file, local headers that agree with the central directory, ASCII names accepted by `qne_core::manifest::is_safe_relative_path`. General readers merge repeated names and tolerate hidden data, which lets two tools disagree about a package. The `zip` crate is a test dependency only, to check that another writer's output is accepted.
2. **Files and a per-module journal.** `active.json`, replaced by rename, is the commit point. Recovery undoes an install that did not reach it and completes every other operation. One lock per store; `&mut self` serializes operations.
3. **Numbered snapshots.** Each update takes its own snapshot (`MigrationStep::snapshot`), and the store lists the ones that exist. One whose operation was cut off by damaged records is neither restored nor discarded: `recover` reports it until the user decides (`discard_preserved`). Restoring it automatically could revert newer good data.
4. **One damaged module never blocks the others.** Unreadable records make that module `Corrupted`: it does not run and `recover` lists it. Its dependencies are unknown, so they constrain nothing. Installing over it repairs it and `uninstall` removes it, both keeping data; the publisher and data schema that bind the data come from `retained.json`, written whenever the data changes version, never from extracted folders. A version that is not yet confirmed keeps its rollback target's dependencies alive.
5. **Migration seam.** `Migration { migrate, restore, discard }`: snapshot before changing, idempotent restore, snapshot kept until the version is confirmed. The database implements this later.
6. **Stay with the ADR-0003 envelope for now; do not switch to `tough` yet.** Decide again before the first public or community release (WP-09 at the latest).

### `tough` 0.24.1, as read from the published crate source

| Topic | Observation |
|---|---|
| Protects more | Root, timestamp, snapshot and targets roles; detects a clock that moved backwards; forgets timestamp and snapshot state when their keys rotate, which recovers from a fast-forward attack; rejects a repeated keyid among signatures. |
| Persistence | Datastore files are written with `tokio::fs::write` (no temporary file, rename or flush), and `root.json` is removed and then recreated. Rollback protection lasts only if the caller supplies a persistent datastore; the default is a temporary directory. |
| Format | Signs canonical JSON (`olpc-cjson`), not DSSE. The registry would have to produce four TUF roles and the timestamp role needs regular re-signing. |
| Cost | Asynchronous (`tokio`), requires `aws-lc-rs` and `rustls` even without the `http` feature; 101 crates against 43 for this crate with `qne-core`. |
| Windows | `cargo build` of a crate depending on it succeeded on this machine (Windows 11, MSVC, neither NASM nor CMake on `PATH`), 5 min 02 s with 2 jobs while other builds ran. |
| Not verified | Its tests were not run; its Windows CI coverage, audit history and any Node signing tool were not checked. |

It does not replace archive validation, installation or explicit revocation; those stay ours either way.

## Consequences

Gaps that remain compared with TUF:

- **Fast-forward** is recovered by replacing every catalog key in a root update (ADR-0003). It needs the root keys and reaches only clients that fetch the new root. An app update that embeds a newer root applies the same rule, comparing only the stored and the embedded root.
- **Freeze.** Only `expiresAt` limits how long an old catalog is served. There is no timestamp role, so the expiry must be short and the registry must re-sign on schedule.
- **Clock.** Time is supplied by the caller; setting the clock back revives an expired catalog.

- **Revocations** come from one catalog. A later catalog that omits one lifts it, including a catalog signed with a stolen key until the keys are replaced.
- **Preserved snapshots** can only be discarded through the store; there is no restore operation yet. A damaged journal leaves the version the data belongs to uncertain: the last recorded one is assumed.

Package rules that publishers must follow: names are ASCII without spaces; no links, comments, ZIP64 or encryption.

## Reversal

Switching to TUF replaces `envelope.rs`, the metadata types and `TrustStore`; `Authorized` is the only thing installation depends on.
