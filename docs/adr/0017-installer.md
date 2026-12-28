# ADR-0017: Installer

Status: Accepted. Date: 2026-12-29. It can be reversed until the first release. Signing and publishing stay with the owner.

## Context

Qne is an executable that somebody has to copy by hand. Windows shows notifications only for a program it knows (ADR-0015). The specification names NSIS and MSI, and asks for less than 20 MB without models.

## Options

1. **NSIS, through Tauri.** Installs for one user, without administrator rights. The template belongs to Tauri and changes with it.
2. **MSI, through Tauri.** Better for companies that manage many computers. Installs for the whole computer and needs an administrator.
3. **MSIX.** Clean removal, but Windows installs it only with a signature it trusts.

## Decision

1. **Option 1, for the current user.** Company editions are not in scope.
2. **The setup of WebView2 is part of the installer,** about 1.8 MB. Windows 11 already has WebView2. By default Tauri's installer downloads that setup and runs it without checking its signature. Now it is loaded when the installer is built, and CI checks that Microsoft signed it.
3. **An older version does not replace a newer one.** It could not read a newer profile. Who wants it has to uninstall first.
4. **Uninstalling keeps the data.** The uninstaller has a box for deleting it, which is not ticked. Tauri's version deletes after that one tick; Qne's asks once more, and "No" is the default answer.
5. **The installer is tested only on CI.** The test writes to the registry and deletes Qne's data, so it refuses to run elsewhere.

## Consequences

- Without a certificate Windows warns of an unknown publisher. A certificate costs money and is the owner's decision.
- The program lies in a folder that programs of the same user can change. An installation for the whole computer would prevent that and need an administrator for every update. Such programs can already do what the user can.
- The installer closes a running Qne, after asking if it has a window.
- NSIS comes from Tauri's GitHub page. Tauri checks it with SHA-1, which is weak.
- "Kaiwen Technologies" is the publisher that Windows lists. The installer remembers its folder under that name.
