# ADR-0018: Updating Qne itself

Status: Accepted by the owner on 2026-12-29. It decides whose code runs on every computer with Qne. The owner allowed building it with test keys; real keys, publishing and releases are separate decisions.

## Context

The specification asks for a signed update of the core with its own version and its own chain of trust, apart from modules, with a check at the start and every six hours, a manual check, visible progress and release notes. Whoever can sign an update controls every installation.

## Options

1. **Tauri's updater plugin.** Finished and used widely. It checks a signature over the installer with one key that is built into the app. The description with version, address and notes is not signed: whoever controls the server can offer an old signed installer as a new one, or hide that there is a new one. The key cannot be replaced without an update that is signed with it.
2. **The signed metadata that Qne has for modules (ADR-0003), with a root of its own.** Signatures over version, size, hash and notes; expiry; versions that never go back; keys that can be replaced. The code exists and is tested, but it is Qne's own, and no person has reviewed it.
3. **No updater.** The user downloads each version. Security fixes then reach few people.

## Decision

1. **Option 2.** A new payload type, `application/vnd.qne.app.v1+json`, in the same envelope and under the same rules for the root, the expiry and the version. The installer is downloaded like a package (ADR-0011) and checked by size and SHA-256 before it runs.
2. **A separate root key.** Someone who gets the key of the module list cannot replace Qne, nor the other way round. The owner creates both, offline. Until then a release contains neither, and shows nothing of updates.
3. **Qne looks, the user decides.** It looks at the start and every six hours. A setting turns that off; a button always works. Qne sends no ID and no version, only the request for the file and the name `Qne`. From that the server learns the address of the computer. Nothing is downloaded or installed before the user agrees.
4. **Installing.** The installer is checked by size and SHA-256 while the file is locked against changes. Qne then finishes what it is writing, closes the profile, starts that same locked file and ends. The installer replaces the program and starts Qne again. If it does not start, Qne starts again as it was.
5. **No way back to an older version.** If a version is bad, a newer one replaces it. A migration is one transaction (ADR-0004), so a failed one leaves the profile as it was. In addition, the profile is copied to `before-update` beside it before a new version changes its format. Only the newest copy is kept, and it is deleted when the user deletes data of a module or changes the passphrase. There is no button for it: it is for a rescue by hand.

## Consequences

- If there is no room for that copy, the profile does not open, and nothing is changed.
- The time of the last accepted file is forgotten if Qne's record of it is damaged. An old but unexpired file could then be offered again, never one older than the installed version.
- One more key to keep safe, and one more file to sign for every release, also when nothing changes, because it expires.
- If the power fails while the installer writes, the program may have to be installed again by hand. The data is elsewhere and stays.
- Tests use keys that they make themselves. No update can reach a user before the owner's key ceremony.
- A person should review this code before the first release.

## What would reverse this

A review that finds Qne's own metadata code too weak. Then option 1, with the version repeated inside the signed part.
