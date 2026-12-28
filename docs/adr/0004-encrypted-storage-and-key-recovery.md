# ADR-0004: Encrypted storage and key recovery

Status: Accepted. Accepted by the owner on 2026-12-24, and the recovery passphrase rule on 2026-12-28.

## Context

Specification sections 12, 57 and 59 require SQLCipher through `rusqlite` on Windows, one database and key per profile, WAL, FTS5, migrations, backup and restore, and a tested key-loss scenario.

## Crypto provider

`libsqlite3-sys` 0.41 compiles SQLCipher from source and needs a crypto provider.

| Option | Finding |
|---|---|
| OpenSSL built from source (`bundled-sqlcipher-vendored-openssl`) | Supported `rusqlite` feature and reproducible from the lockfile. Needs a native Windows Perl, and NASM for the assembly routines. Slow to build. |
| Preinstalled or prebuilt OpenSSL (`OPENSSL_DIR`) | No Perl, but the version and binaries depend on the machine and are not in the lockfile. |
| LibTomCrypt, shipped in `sqlcipher-src` | No Perl. `libsqlite3-sys` has no native feature for it; it needs our own build script or flags that bypass the OpenSSL path. |
| Windows CNG | SQLCipher ships no CNG provider; writing one is custom cryptographic code. |

**Decision:** OpenSSL built from source, with NASM.

- `openssl-sys` 0.9.119 selects `openssl-src` 400.1.0, which is OpenSSL 4.1.0. That is not a long-term support line, and upstream already has a newer patch release. Before a release, check the advisories for the locked version and update.
- NASM is needed for speed, not for correctness. Without it the build silently uses `no-asm`, so builds set `OPENSSL_RUST_USE_NASM=1` to fail instead. The measured difference is in the [benchmark report](../reports/benchmarks/storage-2026-12-24.md).

## Database and keys

- Each profile has a random 256-bit key passed to SQLCipher as a raw key, so no passphrase derivation runs on open.
- WAL, `synchronous=FULL` (the job queue must not lose a committed row on power loss), foreign keys on, 5 s busy timeout.
- One writer thread behind a bounded channel; four read-only connections.
- Migrations are versioned per table owner and applied in one transaction. A database with a newer or unknown owner version is refused before anything changes. Foreign keys are off while migrating, so that rebuilding a parent table does not cascade into its children; `foreign_key_check` must pass before the commit.
- Daily key: the database key protected by DPAPI for the current Windows user.
- Recovery: the same key sealed with XChaCha20-Poly1305 under an Argon2id key (64 MiB, 3 passes, 1 lane) from a passphrase. The JSON envelope records its version, algorithms and parameters.
- A profile is a directory holding generations and a `CURRENT` pointer. Creation and restore build a generation in `new-<random>`, sync and close it, replace `CURRENT` with `gen-<random>`, then rename the directory. Replacing `CURRENT` is the only step that publishes, and it happens only for a complete generation, so a process killed before the rename is finished by the next open. Publishing before the rename leaves no window in which a finished `gen-*` exists without a pointer. Replaced generations are kept.
- The database keeps a copy of the recovery envelope. The copy is used instead of a hash: it needs no further dependency, and it allows repair. If `key.recovery` is missing or differs, the profile still opens with DPAPI, `recovery_intact` returns false and `backup` fails with `RecoveryDamaged` until `repair_recovery` rewrites the file. With DPAPI also lost, a damaged file cannot be recovered from, because the copy is inside the database it would unlock.
- `create` refuses a directory that has generations but no `CURRENT` (`OrphanedData`). A `new-*` left by a killed process does not count as data. Opening renames the generation `CURRENT` names before using it, so no `new-*` ever holds writes made through a profile. After the live generation has opened, under the profile lock, every other `new-<16 hex>` directory is removed; `gen-*` never is, and a failed removal does not fail the open.
- `CURRENT` is accepted only as `gen-` and 16 lowercase hex digits, because it becomes part of a path. Anything else is `DamagedPointer`; a restore still works over it.
- Restore refuses a source that has a non-empty write-ahead log or journal: copying only the database file would drop the data in it.
- The recovery envelope is not part of the public API. Sealing a new one outside a profile would make the file and its copy disagree, and repair would restore the old passphrase. A passphrase change updates both, as described below.
- A backup is a directory: a snapshot made with the SQLite online backup API, and the recovery envelope. Restoring it needs the passphrase, not the original machine. It is staged, checked (`cipher_integrity_check`, `integrity_check`, `foreign_key_check`, schema versions) and only then activated.

## Turkish full-text search

FTS5 `unicode61` folds case and diacritics, so `cicekci` finds `çiçekçi` and `İSTANBUL` finds `İstanbul`. It does not apply Turkish casing: dotless `ı` is its own letter and `I` folds to `i`. So `IŞIK` does not find `ışık`, and `ısparta` does not find `ISPARTA`. Before search is a user feature, index and query a normalized column (for example mapping `ı`, `I` and `İ` to `i`, which trades precision for recall). Not implemented.

## Recovery passphrase

Decided by the owner on 2026-12-28:

- Every profile has one. It has at least 12 characters, counted as Unicode characters. There are no other rules.
- Qne asks for it, twice, on the first start, before anything else, and says what happens if it is lost. In daily use it asks for nothing.
- If Windows cannot give the key back, Qne asks for the passphrase and then protects the key for this Windows account again. The user can go on without the data instead; modules then store nothing, and modules with unknown data cannot be changed.
- The app checks the rule when it makes a profile. `qne-storage` itself refuses only an empty one, and opening never checks the length.

Changing it, a reversible technical choice and not an owner decision: the app asks for the current passphrase, so that nobody who finds the computer open can take the way to the data from its owner. So whoever has forgotten it cannot set another one, although Windows still opens the profile.

Not decided: whether that should be possible, and what replaces a profile whose passphrase is lost.

## Consequences and limits

- Creating a profile requires a recovery passphrase. Without it and without DPAPI the data cannot be recovered.
- Changing the passphrase seals the same key again. The copy in the database changes first and then the file, by a rename. If the process ends in between, the next open with DPAPI makes the file follow the copy, so the new passphrase counts; opening with the passphrase makes the copy follow the file, so the one that was typed goes on to count. A lock keeps a backup from getting one of each.
- Rotating the database key is not implemented. Whoever has the old passphrase and an old recovery file, for example in a backup, can still open the present database. A backup opens with the passphrase in force when it was made. [ADR-0014](0014-backups.md) says what the app adds to it.
- Encryption covers the database and its WAL. Media files are not covered by this work.
- Page-level authentication detects altered pages, not replacement of the whole database by an older valid copy.
- Keys and Argon2 memory are zeroed in Rust, but the `PRAGMA key` text is copied by `rusqlite`, SQLCipher's memory wiping is left off, and pages can be swapped to disk.
- DPAPI does not protect against code running as the same user.
- Superseded generations accumulate until a cleanup with user confirmation exists.
- `CURRENT` is flushed before the rename, but Windows gives no directory flush; power loss during creation or restore was not tested. A rename that Windows refuses, for example because a scanner holds a file open, is retried for about 1.3 s. If it still fails, creation or activation returns an error and puts the previous pointer back. If that fails too, the error is `PublicationPending`: the change takes effect at the next open.
- Module-owned schemas will need their own rule: today an unknown owner blocks opening, which is wrong after a module is uninstalled.
- Licenses to attribute at distribution: OpenSSL (Apache-2.0), SQLCipher (BSD-3-Clause).

## What would reverse this

A supported non-OpenSSL provider in `libsqlite3-sys`, an OpenSSL advisory the crate does not pick up in time, or measured costs that miss the targets in specification section 58.
