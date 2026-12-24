# G03 validation: signed catalog and package installation

Date: 2026-12-24. Crate: `crates/package-manager`. Machine: Windows 11, Rust 1.99.1. Design and TUF comparison: [ADR-0006](../../adr/0006-package-trust-and-install.md). This records evidence; it does not close the gate.

## Commands and results

| Command | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean |
| `cargo test --workspace --locked` | passed: `qne-core` 10, `qne-package-manager` 70 |

`qne-package-manager`: 70 tests passed, 1 ignored (`regenerate`, which rewrites the vectors). The package's tests took 20 to 40 s on a machine that was also running other builds; most of it is the crash tests.

## Required evidence

| WP-00 item | Where |
|---|---|
| Bad signature, thresholds, duplicate signatures and keys | `tests/trust.rs` |
| Key rotation: old and new threshold, version step, restart | `root_rotation` |
| Expiry, rollback, same version with other bytes | `tests/trust.rs` |
| Stolen catalog key: floor reset only when every catalog key is replaced, online and by app update | `replacing_the_catalog_keys_recovers_from_a_stolen_key`, `the_floor_is_forgotten_only_when_every_catalog_key_is_replaced`, `a_surviving_key_cannot_replay_an_older_catalog` |
| Process killed before and after the single write of a root rotation | `a_crash_during_rotation_keeps_root_and_floor_together` |
| Revocation | `revoked_prerelease_and_unknown_releases_are_not_authorized` |
| Hostile archives, built in the test | `tests/archive.rs`, `tests/store.rs` |
| Crash injection | `tests/crash.rs` |
| Failed writes | `disk_full_at_any_install_step`, `a_write_that_fails_keeps_the_old_version`, `a_failed_write_keeps_the_old_metadata` |
| Shared vectors | `fixtures/trust/vectors.json`, 23 cases |

## Review of 53e23fa

The independent review found no P0 or P1. Its P2 and P3 findings are fixed, each with a regression in `tests/review.rs`. With each of eleven fix lines reverted in turn, those tests failed.

| Finding | Fix |
|---|---|
| Rollback could restore a version with missing dependencies | checked at rollback; pending previous versions count as dependents |
| Revocation enforced only at authorization | rechecked at install and rollback; shown by update check, plan and `health` |
| One damaged `active.json` blocked the store, silently | that module is `Corrupted` and reported; repair and uninstall keep data |
| Same digest under two versions reported success | version compared too |
| Directory entry could carry compressed bytes | rejected |
| Unreadable cached catalog failed `open` | treated as absent, floor kept |

## Re-review of 53e23fa..b118e84

Five items, each with a regression that failed with its fix line reverted.

| Item | Fix | Regression |
|---|---|---|
| A repair could overwrite the interrupted update's snapshot | numbered snapshots; cut-off ones are preserved and reported | `a_repair_never_touches_the_interrupted_updates_snapshot` |
| Folders of a failed repair decided the data's version | the recorded version does; the abort removes its folder | `a_failed_repair_leaves_no_trace_of_its_version` |
| Revocations were lost with the cached catalog | stored on their own, later made permanent | `revocations_outlive_the_catalog_that_listed_them` |
| Any catalog role change reset the floor | only when no key survives | `a_surviving_key_cannot_replay_an_older_catalog` |
| A revoked pending version could not be replaced | superseded, keeping the original snapshot | `a_revoked_pending_version_can_be_superseded` |

`Migration` now keeps snapshots by number, and `recover` returns `Recovery { failed, preserved }`.

## Third follow-up

| Item | Fix | Regression |
|---|---|---|
| A damaged `snapshots.json` forced uninstall and data deletion | copied aside and rebuilt; unprovable data is `Unknown` | `a_damaged_snapshot_list_never_blocks_a_module`, `reinstall_over_damaged_bookkeeping` |
| Preserved snapshots could not be restored | journalled `restore_preserved`, which preserves the current data first | `restoring_is_explicit_and_keeps_what_it_replaces`, `restore_of_a_preserved_snapshot` |
| A damaged journal assumed the last recorded data version | recorded as `Unknown` | `a_damaged_journal_leaves_the_data_version_unknown` |
| A later catalog lifted a revocation | accepted revocations accumulate | `revocations_outlive_the_catalog_that_listed_them`, `a_release_stays_revoked_when_a_later_catalog_lists_it_again` |
| The manifest parser accepted duplicate keys | rejected at any depth | `duplicate_object_keys_are_rejected` (`qne-core`) |

Envelope, root and catalog already rejected duplicates. The store's own records and `state.json` are written by this client; duplicate map keys inside them are not checked.

The interoperability run below was repeated at `8bf2ea4`, `46efda8` and `3718aaf` with registry `5f2a00c` and exited 0 each time.

## Review of 945dc1a

| Finding | Fix | Regression |
|---|---|---|
| Another publisher could take over data with a damaged record | unknown data is refused without `UnknownData::Adopt`; an unaccounted-for data folder is unknown | `unaccounted_data_needs_the_users_choice` |
| A hook that kept failing wedged a module | a restore that cannot preserve is dropped; `abandon` for restore, rollback and install abort | `a_restore_that_cannot_*`, `a_rollback_or_install_that_cannot_be_undone_can_be_abandoned`, `abandoning_what_cannot_finish` |
| Forged revocations were permanent and could fill the set | restart after a full catalog key replacement; a full set blocks nothing | `only_replacing_every_catalog_key_restarts_the_revocations`, `a_full_set_never_blocks_a_catalog` |
| Snapshot numbers were reused | high-water mark | `a_discarded_number_is_never_given_out_again`, `an_unlisted_snapshot_is_never_overwritten` |
| Rollback without its snapshot succeeded | refused | `a_rollback_without_its_snapshot_is_refused` |
| A newer app's journal read as damage | journals carry a format number | `a_journal_from_a_newer_app_is_left_alone` |

This replaces two statements under the third follow-up: unknown data no longer installs without consent, and revocations are not permanent across a full key replacement.

Eighteen fix lines were reverted or weakened one at a time; a test failed each time.

## Follow-ups after the recheck of ce072c3

| Finding | Fix | Regression |
|---|---|---|
| A failing `discard` or `list` wedged a module | a snapshot that cannot be discarded stays indexed and preserved; no operation needs a list to finish | `a_snapshot_that_cannot_be_discarded_holds_nothing_up`, `a_hook_that_cannot_list_keeps_a_verified_version_running`, `deleting_data_past_a_snapshot_that_cannot_be_discarded` |
| `abandon` threw away good data when only tidying up had failed | nothing is left unfinished then; `abandon` also retries recovery first | `an_undone_update_is_not_left_to_abandon`, `abandoning_tries_to_recover_first` |
| A missing `sequence.json` reused numbers | clock floor for a module with records | `a_missing_sequence_of_a_known_module_restarts_far_above` |
| Compromise recovery and cumulative revocations were unstated | ADR-0003 | documentation only |

`a_failing_hook_blocks_only_its_module` now fails a `restore`: a failing `discard` no longer blocks anything. Ten fix lines were reverted one at a time; a test failed each time.

## Review of fd8ccc5

| Finding | Fix | Regression |
|---|---|---|
| `delete_data` returned success while snapshots remained, and they could be restored | `DeletionIncomplete`; a mark outside the index refuses restoring and is retried by `recover` | `a_deletion_the_hook_cannot_finish_is_reported_and_retried`, `a_deletion_without_a_list_is_never_called_complete`, `a_damaged_deletion_mark_refuses_restores_and_deletes_nothing`, `a_resumed_deletion_reports_what_is_left`, `a_deletion_whose_journal_is_damaged_still_refuses_restoring` |
| A damaged index was removed by a deletion without a copy | copied aside; bookkeeping only (ADR-0006) | `a_damaged_record_is_kept_aside_when_data_is_deleted` |
| With `list` failing, confirming would discard the unchecked pre-update snapshot (confirmed: rollback was refused and `confirm` still discarded) | `confirm` keeps it then; rollback can be retried | `an_update_that_cannot_be_checked_can_wait_or_be_confirmed_safely` |
| `abandon` hazards were undocumented | method and ADR-0006 | documentation only |

`delete_data` previously returning `Ok` with leftovers was asserted by two tests; they now expect `DeletionIncomplete`.

## Review of 37fab7f

On `fix/wp-03-deletion-record`. Deleting no longer uses a journal: `deletion.json` is written first and holds a state (ADR-0006).

| Finding | Fix | Regression |
|---|---|---|
| A journal damaged mid-deletion lost the request, and `Adopt` handed the data to the module | installing is refused while the folder may remain; `recover` removes it; never removed again afterwards | `an_interrupted_deletion_lets_nothing_move_into_the_data_folder`, `a_data_folder_that_cannot_be_removed_is_reported_and_blocks_installing`, `the_data_of_a_reinstall_is_not_removed_by_an_earlier_deletion` |
| A damaged unsettled mark became settled | state `unverifiable`: reported every time, nothing discarded or removed | `a_damaged_unfinished_deletion_waits_for_the_user`, `a_damaged_deletion_mark_refuses_restores_and_deletes_nothing` |
| A damaged mark blocked restores for good | `delete_data` again, or the new `keep_after_damaged_deletion` | `keeping_after_a_damaged_record_makes_snapshots_restorable_again` |
| A retry with a lost index hid newer snapshots | the index is rebuilt from the whole list | `a_retried_deletion_with_a_lost_index_keeps_newer_snapshots_listed` |
| Misplaced comment; partial files of an interrupted `preserve` | moved; stated in the `Migration` contract and ADR-0006 | documentation only |

`no_crash_or_damage_completes_a_deletion_early_or_brings_data_back` kills the process at each step of a deletion (working hook, failing discard, retry, repeat over a damaged record), then damages or removes each record in turn and recovers with a working, non-discarding or non-listing hook. It requires that nothing remains unless a failure is reported, that neither a restore nor a plain or adopting install brings the data back, and that deleting again succeeds. As first written, its install check could not fail: the hook overwrote the state file that was compared, and it ran only after recovery had removed the folder; see the next section. Removing `deletion.json` itself is left out: it erases the request. Two records damaged at once were not tried.

API additions: `keep_after_damaged_deletion`, `StoreError::DeletionUnverifiable`, `StoreError::NothingToResolve`, `DeletionIncomplete.data_remains`. A `DeleteData` journal from earlier development builds now reads as damaged; none was released.

Results for this round replace the table at the top, for the two crates only: fmt clean; clippy `-D warnings` on `qne-core` and `qne-package-manager`, all targets, 0 findings; tests `qne-core` 7 + 4, `qne-package-manager` 118 passed, 1 ignored (3 to 8 minutes on this shared machine, most of it the crash and damage tests); registry interoperability at `5f2a00c` exit 0. The workspace-wide commands were not run.

## Review of 37fab7f..4528da2

| Finding | Fix | Regression |
|---|---|---|
| The sweep's "data came back" assertion could not fail | a hook whose migration keeps existing data; also checked before recovery | the sweep, with the `requested` refusal removed |
| `keep_after_damaged_deletion` did not warn | rustdoc | documentation only |
| A damaged record came to cover data written after the deletion | an install over an empty folder with no snapshot settles it; other cases documented in ADR-0006 | `a_new_install_over_nothing_settles_a_damaged_deletion_record`, `a_damaged_deletion_record_stays_while_snapshots_are_held` |
| After a partial removal and `keep`, data passed as a known version | marked `Unknown` before removal | `data_left_by_a_partial_removal_is_unknown` |
| `deletion.json` had no format number | format 1; newer is refused and left unchanged | `a_deletion_record_from_a_newer_app_is_left_alone` |

Run at `2ba66de` on a private copy: fmt clean; clippy `-D warnings` (both crates, all targets) 0 findings; tests `qne-core` 7 + 4, `qne-package-manager` 122 passed, 1 ignored; registry interoperability at `5f2a00c` exit 0. Six mutations, all caught: the `requested` refusal removed (the sweep alone fails with "data came back", and so do two review tests), no `Unknown` mark before removal, never settle, settle despite held snapshots, a newer format taken for damage. The 22 mutations of the previous section were not rerun.

## Mutations

Each replaces one line or block in `src/store.rs` (or `src/trust.rs`), after which `cargo test -p qne-package-manager` must fail. All listed were caught.

The list of 10 ran at `3718aaf`. The list of 14 ran at `b2bc37a`, one at a time, on a private `git archive` copy of that commit, together with fmt, clippy, both crates' tests (core 7 + 4, package manager 111 passed, 1 ignored) and the registry interoperability run at `5f2a00c` (exit 0). Earlier runs of the 14 are discarded: another process ran the same script against the working tree while they ran.

After ce072c3 (10): make a failed discard during an operation fatal; forget the index entry after a failed discard; rebuild the index on release without a list; make a discard failure during `delete_data` fatal; make a list failure during `delete_data` fatal; drop leftovers from the index after a deletion; let `discard_preserved` ignore a failed discard; keep the restore journal when recording the preserved snapshot fails; let `abandon` skip its recovery attempt; start a missing sequence at zero.

After fd8ccc5 (14): report an incomplete deletion as success; count an unlisted deletion as complete; allow restoring a marked snapshot; no retry in `recover`; leave the given-number mark out of `through`; let new numbers ignore the mark; replace a damaged mark with zero; retry deletion from a damaged mark; no copy of a damaged index; no copy of a damaged data record; drop a leftover from the index; let `abandon` swallow `DeletionIncomplete`; let `confirm` discard without a list; do not write the mark before discarding.

After 37fab7f (22), all caught, on a private copy: allow installing while the folder may remain; record a folder that could not be removed as removed; remove the folder again after a reinstall; report an unverifiable deletion as complete; treat a damaged record as requested; treat it as complete; allow installing over unverifiable data; let a damaged record cover nothing; let `keep_after_damaged_deletion` resolve any state; do not rebuild a lost index; report an incomplete deletion as success; count an unlisted deletion as complete; allow restoring a covered snapshot; no retry in `recover`; write the record after the work; leave the given-number mark out of `through`; let new numbers ignore the record; no copy of a damaged index; no copy of a damaged data record; drop a leftover from the index; let `abandon` swallow an incomplete deletion; let `confirm` discard without a list. 20 ran at `eeb169e`. "No copy of a damaged data record" survived there, which led to a test case (`ff048a6`), and the lost-index mutation did not compile; both were then run at `ff048a6` and caught.

## Crash injection

A child test process calls `std::process::abort` at a named step; the parent runs recovery twice and compares everything observable (active record, version folders and their files, data record, snapshot list, data, snapshots) with the complete old or complete new state. 164 injected crashes:

| Operation | Crashes | Expected result |
|---|---|---|
| First install | 16 | old before `active.json` is replaced, new from then on |
| Update with data migration | 16 | same |
| Superseding a revoked pending version | 17 | same |
| Repair of a damaged module | 16 | same |
| Confirm | 6 | old only if the journal was not written, else new |
| Rollback of an update | 8 | same |
| Rollback of a first install | 7 | same |
| Uninstall | 5 | same |
| Uninstall of a damaged module | 3 | same |
| Delete data | 5 | old only if the deletion record was not written, else new |
| Recovery of a damaged journal | 2 | new |
| Restore of a preserved snapshot | 10 | old only if the journal was not written, else new |
| Reinstall, adopting unknown data, over a damaged index and record | 20 | old (bookkeeping rebuilt) before `active.json` is replaced, new from then on |
| Abandoning a restore, rollback or install abort | 11 | abandoned |
| Delete data past a snapshot that cannot be discarded | 6 | old only if the deletion record was not written, else new |
| Delete data over damaged records | 9 | old (bookkeeping rebuilt) only if the deletion record was not written, else new |
| Retrying an unfinished deletion | 1 | new |
| Dropping a restore that cannot preserve | 4 | old |
| Replacing a damaged sequence | 2 | old, then a high number |

A further 19 deletion crashes feed the damage test described under "Review of 37fab7f" (684 checked combinations).

A further six kill the recovery of a half-finished update, supersede or repair a second time (expected: old), and two surround the single write of a root rotation.

Steps: every temporary-file rename, staging, copy, each extracted file, journal, directory move, half-way through the migration hook, activation, cleanup, each restore stage, the quarantine of a damaged record, and each recovery stage.

Failpoints exist only in the test build (`cfg(test)`).

## Registry pipeline to client

qne at `f408de6` (branch `feat/wp-00-package-trust`), qne-registry at `5f2a00c` (branch `feat/wp-00-pipeline`, clean tree), Node 22.16.0.

```
node <qne-registry>/tests/make-interop.js <empty-dir>
cargo run -q --locked -p qne-package-manager --example verify_registry -- <empty-dir>
```

Both a freshly generated set and the set already in `%TEMP%\qne-interop` (registry commit not recorded for that one) exited 0 and printed:

```
official.counter 1.0.0 active
official.notes-lite 1.0.0 active
```

The same fresh set with one byte appended to a package exited 1 (`package size or digest does not match the catalog`). No deviation from ADR-0003 appeared on either side. The example uses the public API only and passes the whole `root.dsse.json` envelope as the embedded root: the client's anchor is a self-signed envelope, not the bare payload. One sample module requests `storage.module`; neither has dependencies, several releases, revocations or a root rotation.

## Not proven

- **Power loss.** An aborted process leaves the OS cache intact. Files are flushed (`FlushFileBuffers`), but directories are not, so the order of renames after a power cut rests on NTFS metadata journaling.
- **A real full disk.** Failures are injected at the named steps, plus one real failure from a blocked file name. A failure in the middle of a single write was not produced.
- **Antivirus and open files.** The rename retry and best-effort deletion were not exercised against a process holding files open.
- **Second process.** Locking was tested with two handles in one process.
- **Symlinks on disk.** The store does not check for links or junctions planted in its own directory; that attacker runs as the same user (outside the threat model).
- **Archive parser.** Single-byte corruption and truncation of one small archive produced no panic. No fuzzing was done.
- **Registry interoperability beyond the two sample modules.** The vectors were run by this crate only, and the run below covers a first install of two small packages.
- **No independent security review.**

## Contract questions for the registry

The catalog shape leaves these open. This crate chose the strict reading.

1. `releases[].permissions` uses the manifest's objects (`capability`, `reasonKey`, `hosts`) and must equal the manifest's list, in order.
2. `sdkRange`, `coreRange`, `platforms` must equal the manifest's.
3. Ranges use Rust `semver` syntax: comparators separated by commas, no `||`, and a bare `1.2.3` means `^1.2.3`. In a revocation write `=1.2.3` for one version.
4. Releases carry no `dependencies`. The resolver therefore needs each candidate's verified manifest (`DependenciesUnknown`). Adding the field to the catalog would let one resolution pass plan everything.
5. Prereleases are never offered or authorized. Two releases that differ only in build metadata are rejected.
6. Unknown fields are rejected in envelopes too.
