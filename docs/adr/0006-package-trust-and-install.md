# ADR-0006: Package verification, installation journal and the TUF question

Status: Accepted. Accepted by the owner on 2026-12-24. A human security review is still required before the first public release.

## Context

ADR-0003 fixes the signed envelope. Gate G03 also needs a way to read untrusted archives, survive a crash during an update, and a decision on `tough`, the Rust TUF client, before a production trust system is built.

## Options

For archives: a general ZIP library, or a strict reader of a subset. For installation: a database transaction, or files with a journal. For trust: keep the ADR-0003 envelope, or move to TUF through `tough` 0.24.1.

## Decision

1. **Own reader for a ZIP subset** over `flate2`: stored or deflate, one disk, no ZIP64, no comments, entries that tile the file, local headers that agree with the central directory, ASCII names accepted by `qne_core::manifest::is_safe_relative_path`. General readers merge repeated names and tolerate hidden data, which lets two tools disagree about a package. The `zip` crate is a test dependency only, to check that another writer's output is accepted.
2. **Files and a per-module journal.** `active.json`, replaced by rename, is the commit point. Recovery undoes an install that did not reach it and completes every other operation. One lock per store; `&mut self` serializes operations.
3. **Numbered snapshots.** Each update takes its own snapshot (`MigrationStep::snapshot`), and the store indexes the ones that exist and what each holds. One whose operation was cut off by damaged records is neither restored nor discarded automatically, because that could revert newer good data: `recover` reports it until the user decides (`preserved`, `restore_preserved`, `discard_preserved`).
   - Numbers are never reused: the highest one given out is kept in `sequence.json`, apart from the index and across `delete_data`. A damaged one, or one missing from a module that has records, restarts from the time in milliseconds, far above any count.
   - **Restore** is journalled and needs the module uninstalled, so that no running version meets another version's data. It first preserves the current data under a new number, keeps the restored snapshot, and records what the data now is; the next install migrates from that. If preserving fails, the journal is dropped: nothing was touched.
   - **Damaged bookkeeping never costs data.** A damaged `snapshots.json`, `retained.json` or `sequence.json` is copied to `<name>.damaged-<n>` and rebuilt. A missing or damaged index is rebuilt from `Migration::list`. What cannot be proven is `DataVersion::Unknown`, as are a non-empty data folder without a record and the data after a damaged journal.
   - **Unknown data fails closed.** Installing over it is refused (`UnknownData`) unless the caller passes `UnknownData::Adopt` to `install_with`, which should reflect the user's decision. A known publisher still applies. The migration is told the data is unknown, and the new publisher and schema are recorded only after it succeeded. No rollback can put old code on unknown data: a version with a predecessor always knows what its data was.
   - **Unfinishable operations have an exit.** `abandon` is the last resort, only after `recover` has failed repeatedly, for a restore, rollback or install abort whose snapshot cannot be put back: it replays the operation once itself and refuses if that works. That replay may complete a pending confirm, uninstall or deletion (returning `NothingToAbandon`, or what is wrong with the deletion), and a single passing failure during it is enough to mark a healthy module damaged. Otherwise the data becomes unknown, every snapshot stays, and a module that was installed is left damaged.
   - **Tidying up never holds a module up.** A snapshot that `Migration::discard` cannot remove stays in the index and shows as preserved; the operation completes. A deletion is the exception in what it reports, below. If `Migration::list` fails while the index has to be rebuilt, the index is left as it is. What needs the list before it starts (install, rollback, restore) is refused instead: no number or snapshot is guessed. A confirmed version keeps running. A rollback that was refused can be retried once the list works; confirming instead keeps the pre-update snapshot as preserved, since it could not be checked.
   - **A deletion is never reported complete while data may remain.** It uses no journal. `deletion.json` is written durably before anything is touched and alone says what is left, in two fields: `through`, the highest number ever given out (numbers are never reused, so it covers snapshots no one can name), and `state`. It carries a format number like the journal; a newer one is refused and left unchanged.

     | State | Meaning | Effect |
     |---|---|---|
     | `requested` | The data folder may still be there | Install, `Adopt` included, is refused; every snapshot is covered, so none can be restored. `recover` discards snapshots and removes the folder |
     | `data-removed` | Folder gone, hook may hold snapshots | `recover` retries the hook. The folder is never removed again, so a reinstall's data is safe |
     | `complete` | Nothing left | None |
     | `unverifiable` | The record was damaged | `recover` reports `DeletionUnverifiable` every time and nothing is discarded or removed |

     `delete_data` and `recover` return success for a module only at `complete`; otherwise `DeletionIncomplete`, saying whether the folder or snapshots are left, or `DeletionUnverifiable`. Covered snapshots show as `delete_requested` and cannot be restored. The record is separate from the index, so a lost index changes nothing, and a retry rebuilds the index from the hook's whole list, so newer snapshots stay visible.
   - **A damaged deletion record is resolved by the user, never silently.** It might have been complete or barely started. The clock value becomes `through`, so everything then existing stays refused, and an uninstalled module with a non-empty data folder cannot be installed over. The caller either calls `delete_data` again, or `keep_after_damaged_deletion`, which makes what is there restorable and installable again. The second may bring back what the user had asked to delete, so the app needs the user's explicit confirmation and has to say that when asking. An installed module keeps running; its data came after any deletion.
   - **An install over nothing settles it.** If the data folder is empty and the hook lists no snapshot when a module is installed, nothing the record could cover exists, and it becomes `complete`. Otherwise it stays: damaged after a reinstall had already written data, or while the hook holds a snapshot, it still asks the question after the next uninstall although the data may be newer than the deletion. The app has to say so: "what is here may have been created after you deleted; deleting removes it too".
   - **A removal cut short leaves unknown data.** The data record is marked `Unknown` before the folder is removed, so after `keep_after_damaged_deletion` a partly removed folder needs `Adopt`.
   - A record that is removed, not damaged, leaves no trace of the request: nothing is refused then.
   - **Damaged records survive a deletion as copies.** `snapshots.json` and `retained.json` hold version numbers, schema numbers and publisher names, no module data, and only the store ever wrote them, so keeping the `.damaged-<n>` copy as evidence does not conflict with deleting the data.
   - **Journals carry a format number.** One from a newer app is refused and nothing of that module is changed. The number must be raised with any change to the journal.
   - A rollback is refused if `Migration::list` no longer has its snapshot.
4. **One damaged module never blocks the others.** Unreadable records make that module `Corrupted`: it does not run and `recover` lists it. Its dependencies are unknown, so they constrain nothing. Installing over it repairs it and `uninstall` removes it, both keeping data; the publisher and data schema that bind the data come from `retained.json`, written whenever the data changes version, never from extracted folders. A version that is not yet confirmed keeps its rollback target's dependencies alive.
5. **Migration seam.** `Migration { list, preserve, migrate, restore, discard }`: snapshot before changing, idempotent preserve and restore, only complete snapshots listed (including those of no data), restoring no data leaves no files, snapshot kept until the version is confirmed. The hook also removes what an interrupted `preserve` or `migrate` left of an incomplete snapshot: `list` does not name it, so the store cannot know of it, and no deletion reaches it. A migration from `Unknown` data must establish the format itself or fail. The database implements this later.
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

- **Revocations** accumulate until every catalog key is replaced (ADR-0003). Deleting the client's trust state forgets the set; a damaged state file makes the trust store fail to open instead.
- **Adopted unknown data** has no downgrade check, and no publisher check if that is unknown: the migration hook is then the only guard.
- While `Migration::list` fails, a module cannot be updated, rolled back or restored, and `recover` reports it if its index has to be rebuilt. Only the journal carries a format number: other records from a newer app read as damaged.

Package rules that publishers must follow: names are ASCII without spaces; no links, comments, ZIP64 or encryption.

## Reversal

Switching to TUF replaces `envelope.rs`, the metadata types and `TrustStore`; `Authorized` is the only thing installation depends on.
