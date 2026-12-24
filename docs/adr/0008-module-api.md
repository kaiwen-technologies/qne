# ADR-0008: Module interface

Status: Accepted. Accepted by the owner on 2026-12-24, including the clipboard risk named under Consequences.

## Context

A module runs in a sandboxed frame and cannot call the host (ADR-0007). To be useful it must know how Qne looks and ask for things that need a permission. The manifest already names the permissions (ADR-0002), but nothing enforced them.

## Decision

1. **`window.qne`, provided by the host.** An initialization script puts it into every module frame. A module bundles no code for the protocol, so the protocol can change with Qne.
2. **The shell passes messages on unread.** It adds the number of the opening, which it knows itself. The module's identity and permissions therefore never depend on what the module says.
3. **The host decides.** Rust parses each message strictly, looks up the module of that opening and checks its manifest.
4. **Rules that a module cannot break by accident close it:** a malformed message, one over 64 KB, or more than 20 in two seconds. So does posting anything but short strings to the parent window, which a library may do. The script spreads calls, 10 per two seconds, lets a call that is too long fail, and replaces half characters, which Rust would not accept. An unknown call or a missing permission is only answered with an error.

| Call | Permission | Notes |
|---|---|---|
| `qne.ready`, `qne.context`, `qne.onContext(listener)` | none | Theme and language. The page also gets `lang`, `data-theme`, `color-scheme` and the colours `--qne-background`, `--qne-surface`, `--qne-foreground`, `--qne-muted`, `--qne-border`, `--qne-focus` |
| `qne.clipboard.writeText(text)` | `clipboard.write` | Only within about five seconds after the user clicked or typed in the module, and while Qne's window is active |

A failed call rejects with an error whose `code` is `denied`, `inactive`, `too-long`, `unknown` or `failed`. ADR-0009 adds `invalid` and `busy`.

## Alternatives

- **A bundled SDK** that speaks the protocol: every module would carry its own version of it. A package with types only can follow.
- **Checking permissions in the shell:** the shell would have to parse untrusted input, and a second check in Rust would be needed anyway.

## Consequences

- The initialization script is not part of the boundary. A module can replace it, and then only the rules above apply.
- After a click for any purpose, a module with the permission can replace what the user copied elsewhere, such as an account number. Browsers have the same limit. The permission text names the click.
- The browser does not tell the shell where a click was. For 5.2 seconds after input in Qne itself, writing is refused. The script tries again until then, but a click in the module in the first moments after one in Qne can expire first, and the call fails with `inactive`.
- Storage waits for encrypted profiles. Network access is described in ADR-0009. Notifications and jobs are not offered yet and answer `unknown`.

## Reversal

Calls can be added freely. Changing or removing one needs a new SDK version, which modules name in `sdkRange`.
