# ADR-0022: Connecting modules

Status: Proposed. It gives modules a new right, so the owner decides. No code exists. Date: 2026-12-31.

## Context

A module sees only its own data (ADR-0013). So Focus cannot offer the tasks of Tasks, and work that was done does not count for a habit or a goal. The specification asks for that: one module never writes into the data of another, what is done counts once, also after a crash, and a module works without the others (sections 52 and 57).

## Options

1. **Events through the outbox** (ADR-0005). It was made for this. But a module that is connected later gets no earlier events, so Focus would not know the tasks that exist already. The host would also have to run or store something for modules that are closed.
2. **Reading all data of another module.** Little to build, but the user could not see what is given away, and every change of how a module stores its data would break the others.
3. **A shared list.** A module keeps a copy of what others may see under keys of its own, and a connected module can read those.

## Proposal

Option 3.

1. **What is shared** is declared in the manifest: a name with a version, such as `open-tasks.v1`, and a text that tells the user what is in it. Its values are ordinary values of the module under `shared:<name>:<id>`. They are written in the same transaction as the rest, and count for the same limits, backups and copies before updates.
2. **Who reads** declares the module and the name in its manifest. It gets `qne.shared.entries(module, name)`, and nothing to write with.
3. **The user connects.** Every connection of a reader with one list is off at first and is made in Qne's own window, never in that of a module. It names both modules and what is shared, and can be ended there at any time. If an update declares something else, it is asked again.
4. **The host checks** at every call: the connection, both manifests, and that the sharing module is installed. Otherwise the answer is `denied`, or `unavailable` if that module is gone.
5. **Counting once:** every entry has an ID that stays the same. The reader stores that ID in the same write as what it counted. After a crash it reads the list again.
6. **No module with network access may read** a shared list at first, because it could send it away.

The first two would be the open tasks for Focus, and finished work of Focus for Habits and Goals.

## Consequences

- What a reader has copied stays with it after the connection has ended. The window has to say so.
- The reader sees changes when it is opened, not at once. A habit is counted once the user opens Habits.
- The sharing module keeps some data twice.
- Focus cannot tick off a task. That would be a command to another module, which is a decision of its own.
- This does not use the outbox, which the specification names. The same two promises are kept, by the IDs.

## What would reverse this

A connection that must have an effect while the reader is closed, such as a reminder that depends on another module.
