# ADR-0014: Backups that carry the origin of module data

Status: Accepted by the owner on 2026-12-28.

## Context

ADR-0004 can copy and restore the encrypted database of a profile. Which version and publisher wrote the data of a module is recorded outside it, in the package store (ADR-0006). After a restore on a new computer nobody would know that, and data that no record accounts for is given to nobody (ADR-0013). On the same computer the records would describe data that is no longer there, and old code could run on newer data.

## Options

1. **Copy the package store into the backup too.** Then a backup holds program files, which have to be verified again, and two stores have to be replaced at the same moment.
2. **Keep the origin only in the database.** One place, but the package store would depend on an open profile for every change, and its tested crash recovery would have to be made again.
3. **Write the origin into the copy when a backup is made,** and bring the records in line after a restore.

## Decision

Option 3.

1. **A backup is a folder** named by its time, with the encrypted database and the recovery file. The passphrase of that time opens it. The copy is described and verified before the recovery file completes it. If anything fails, the folder is removed.
2. **The description is written only into the copy:** when it was made, and publisher, version and data schema for each module with data. Copies that were made for undoing an update are left out.
3. **Restoring changes nothing until everything has been checked:** passphrase, integrity, schema versions, the description, and the installed modules. It is refused if the data of an installed module is newer than that module, comes from another publisher or is of unknown origin, or if an update still has to be kept or undone. All modules have to be closed. If the present data cannot be read, nobody can decide about an update any more, so an open one does not stand in the way of a restore: it is kept.
4. **After the restore** the description is still in the database. Before the next change of any module, and at every start, the package store takes it over: data of modules that are not installed gets its origin, an installed version takes its data over as after an update, and notes about snapshots and deletions are dropped, because they were about other data. A module in the middle of an interrupted operation has to be installed again. Only then is the description removed. This can be repeated, so the process may end in between. Until it is done no module runs and no further backup is made.
5. **The folder is picked in a dialog of Windows that the host opens.** No page can name a path.

## Consequences

- Not in a backup: the modules themselves, which modules are disabled, hidden or without the network, and settings such as the theme.
- The replaced data stays on the disk as an older generation (ADR-0004), and nothing removes it yet. Restoring often costs space.
- If an interrupted operation of a module could not be finished, a backup made then does not know what wrote its data. On another computer no version gets that data.
- Data that a module had deleted comes back if the backup still has it.
- Jobs and events are in the database and so in the backup. After a restore, waiting ones would run again. No kind of job exists yet. Whoever adds the first one has to decide this.
- There are no backups on a schedule. The app does not remind the user.
- `rfd` is a new dependency, for the dialog.

## What would reverse this

Option 2 becomes better if several profiles share the installed modules, because the origin then belongs to each profile anyway.
