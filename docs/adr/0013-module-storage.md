# ADR-0013: Module storage

Status: Proposed. The code is on a local branch; no release opens a profile yet, so no module can store anything in one.

## Context

Modules such as notes need to keep data. ADR-0004 gives every profile one encrypted database and says that modules never get SQL access. ADR-0006 gives the package store a hook that takes, restores and discards numbered snapshots of module data, and until now nothing stood behind it.

## Options

1. **A database file for each module.** Easy to delete and to measure, but every open module costs a connection and a writer, and a change of a module and a job (ADR-0005) could not be made in one transaction.
2. **Tables that a module defines.** Fast queries, but the host would have to check and run what an untrusted module wrote, and `schema_version` refuses a database with an unknown owner, which an uninstalled module would be.
3. **Values under keys, in tables of the host.** Little for a module to get wrong and little for the host to check. A module has to do its own searching.

## Decision

Option 3, in `crates/module-data`.

1. **Interface:** `qne.storage` with `get`, `set`, `remove`, `write` and `entries` (`packages/module-sdk`), permission `storage.module`. `write` makes several changes in one transaction. Values are JSON; the host does not read them.
2. **Whose data it is** comes from the opening that a message arrived on, like every other call (ADR-0008).
3. **Limits:** 100,000 values and 64 MB for each module, keys of 200 ASCII characters. One call has at most 64 K characters, and one page of `entries` 512 KB. A module over its limit can still remove and shrink.
4. **Without an open profile** every call fails with `unavailable`. Nothing is stored without encryption instead. If a profile exists but is not open, no module can be installed, updated, undone or deleted either, because nobody knows what it has stored. Without this, undoing an update could delete data. Uninstalling still works, because it keeps the data.
5. **Updates:** the host copies the module's data before an update and puts the copy back if the update is undone. It never converts data; the new version does that when it runs. Undoing loses what was stored since the update, and the app says so where it offers to undo.
6. **Closing:** what a module sent before it was closed is still stored, for up to five seconds. Before a version changes, the host waits for such calls and refuses later ones, so an old version never writes into the data of a new one.
7. **Deleting** is offered only for modules that are not installed, after a question that names the size and says that it cannot be undone. It removes the snapshots too. The hook of ADR-0006 gained `holds_data` and `erase`, because the data is no longer in a folder that the store can remove itself. A deletion that was interrupted goes on at the next start with the profile open.
8. **Data that no record accounts for** is given to nobody: installing over it is refused.

## Consequences

- There is no search. Full-text search over module data needs its own decision, with the Turkish rules of ADR-0004.
- A copy before an update doubles the space that a module uses, until the update is kept or undone.
- Deleted data leaves the database at once, but SQLite reuses its pages later, so an encrypted remainder can stay in the file. Whoever has the key could find it. Backups are not changed.
- Modules are installed for the computer and data belongs to a profile. With several profiles an update has to copy the data of each, also of those that are locked. That is not solved; there is one profile.
- The release build now contains SQLCipher and OpenSSL, although it opens no profile.
- A module that is closed loses what it had not sent yet. The host cannot know about it.

## What would reverse this

A module that needs queries which loading all of its values cannot serve in reasonable time. The tables of the host could then get indexes that a module declares.
