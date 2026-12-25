# ADR-0010: Keeping the user's network choices

Status: Accepted. Accepted by the owner on 2026-12-25, including the unencrypted file and the choice belonging to the Windows account.

## Context

ADR-0009 lets the user take the network away from a module, but only until Qne ends, and without an interface. The owner requires the choice to be stored before an interface offers it.

## Decision

1. **One choice per module**, by module ID, in `module-network.json` next to the preferences. It holds after a restart, an update and a reinstall. Without a choice, a module may use the hosts in its manifest, which the user saw before installing.
2. **If the file cannot be read, no module gets the network**, because nobody knows then from which modules it had been taken. The user gives it back one by one. This also holds for modules installed later. The page says why. A file to which a newer version of Qne has added something counts as unreadable as well.
3. **A choice that cannot be saved never gives more than the user wanted.** Taking the network away counts at once, and the page says that it will not outlast a restart, until a later choice is saved. Giving it back counts only after it was saved.
4. **The history is not stored.** It lasts until Qne ends. A stored one would be a record of the user's activity in an unencrypted file.
5. The interface says that a module can send without a click, and that the history is not proof of everything a module did.

## Consequences

- The file is not encrypted, so that it can be read before a profile is unlocked. It shows module IDs and choices to programs of the same Windows account. Those can also change or delete it; a missing file means that no choice was made.
- The choice belongs to the Windows account, not to a profile. This has to be looked at again when there are profiles.
- An update that asks for more hosts does not turn the network on again.

## Alternatives

- **In the preferences file:** a damaged one gives the defaults, which would silently give the network back.
- **A choice per host:** more to understand, without a known need. It can be added to the file and to `allow_network`.
- **Storing the history in the encrypted profile:** possible once profiles are connected.

## Reversal

Without the file, all modules follow their manifests again.
