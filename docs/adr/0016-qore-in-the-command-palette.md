# ADR-0016: Qore in the command palette

Status: Accepted. Date: 2026-12-28. It gives modules no new rights and can be reversed.

## Context

Qore turns "koyu temaya geç" into a typed intent (its ADR-0001 to ADR-0003), but Qne does not use it. Qne's palette finds an action only if every word of the text occurs in its title. Qore must not depend on Qne, is not published, and is alone responsible for the rules about negation and doubt.

A manifest can name actions, but nothing runs them: no module could be told about one, their parameters are JSON Schema while Qore knows five types, and it is not decided what a module may do because of a command.

## Options

1. **Qore in the interface, compiled to WebAssembly.** Another build and another copy of the module list, which the page would have to keep right.
2. **Qore in the host, with a graph that lives as long as Qne** and is told about every change of a module. Fast with ten thousand definitions, but forgetting one change leaves a command for a module that is gone.
3. **Qore in the host, with graphs made for each question** from the modules that may run at that moment.

For the version: a copy of the source, a published crate, or a Git revision.

## Decision

1. **Option 3.** Nothing can be stale, because nothing is kept. Making the graphs costs time for each question; option 2 stays open if it becomes too much.
2. **`qore-core` is a Git dependency with a fixed revision.** `Cargo.lock` keeps it. A newer one is a change like any other dependency.
3. **Qore only suggests what the palette can already do.** The host answers with the IDs of palette actions; the interface leaves out those it does not know, such as those of hidden modules. The action runs when the user picks it, with its title in view. So picking is the confirmation and the answer to a question at once, and what runs is what the interface offers at that moment, not what it was when Qore answered.
4. **What the search finds comes first, then what Qore adds.** So an answer that comes a moment later never puts another action under the Enter key.
5. **Modules contribute only their name, and each has a graph of its own.** A module chooses its name. In one graph, a longer name hides everything that a shorter one answers to: a module called "Go to settings" would have taken the place of the settings. Qne's own answers come before those of modules.
6. **The text is not stored or logged,** and leaves the computer as little as anything else.

## Consequences

- `@qore/sdk` is not used. Its order of confirming, authorizing and checking once more is needed as soon as something runs without being picked: with voice (WP-06) and with actions of modules.
- Commands of modules ("add a note") are not possible. They need a decision of their own: how a module gets an action, whether it is opened for it, and what may run without a question.
- Qore understands what is registered and little more. Half of the ordinary commands in its blind test were not understood. For the user this means that nothing is suggested.
- Building Qne needs the Qore repository to be reachable once.

## What would reverse this

If a graph for each question takes too long with real modules, option 2. Without Qore, the palette works as before.
