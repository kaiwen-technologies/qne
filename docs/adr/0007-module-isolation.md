# ADR-0007: Module isolation

Status: Accepted. Accepted by the owner on 2026-12-24. Evidence: [module isolation report](../reports/validation/module-isolation-2026-12-24.md).

## Context

Third-party code must not run in the main React context, and Tauri capabilities alone do not separate modules that share a WebView (specification sections 23, 50, 56). WP-00 compared a sandboxed iframe with a WebView per module.

## Findings that drove the decision

- Tauri's `__TAURI_INTERNALS__.invoke` is present inside iframes. A frame without a CSP reaches the host; only the command permissions refuse it.
- CSP does not stop WebRTC, and a CSP-blocked nested frame still opens a TCP connection to the attacker's host.
- Navigation in a module's own WebView reached the network even though the navigation handler refused it.
- With every layer below in place, neither variant reached the network or a privileged command.
- A hung module did not stall the shell in the iframe variant; WebView2 used one renderer process per module.
- An idle module cost about 11-12 MB (iframe) or 13-14 MB (WebView) of private working set.

## Decision

The `isolated` tier uses a **sandboxed iframe**, and every one of these layers is required:

1. `sandbox="allow-scripts"` only, so the module has an opaque origin.
2. One host name per opening of a module, `<scheme>.<module>.i<number>.localhost`. Chromium shares a process between hosts whose last two labels are equal, so without the number a hung module blocked its own next opening, and modules such as `a.notes` and `b.notes` could have shared a process. (Changed on 2026-12-24; it was one host per module.) Tauri treats exactly `<scheme>.localhost` as local, so modules must never be served from it.
3. A strict response CSP: no network, no inline script, no eval, no forms, no frames.
4. WebRTC removed by an initialization script in all frames.
5. No network for the whole WebView, through a dead proxy. Rust performs all network access. Remote images reach the UI only through a host-served, validated cache.
6. Every app command declared in the build manifest and granted per window label. Modules are granted none.
7. Module traffic uses a `MessagePort` that the shell binds to an identity when it creates the frame. Window messages and claimed IDs are ignored.

8. Limits enforced by the host, outside WebView2. While a module is open, the host ends its process if it uses more than 1 GB, if WebView2's browser process grows by more than 256 MB within 30 seconds, or if the shell's page does not answer the host for four seconds. The host asks through the DevTools protocol, because WebView2 counts a script run with `ExecuteScript` as input of the user. It also ends a process that outlives its module by two seconds. A module's process runs at a lower priority than Qne and WebView2. (Added on 2026-12-24.) Since 2026-12-28 this begins one second after Qne first sees the process, because some processes that lost their priority while they started hung. A module's messages queue up in the browser process, and so does the shell's request to remove the frame. On a slow machine a flood therefore kept its own frame alive and froze the window for more than a minute while the queue grew to 4.4 GB.

The shell unmounts a module that misses its heartbeat. The `trusted` tier stays reserved for packages marked official in signed metadata.

## Consequences

- The boundary depends on Chromium behaviour and flags that can change with the Evergreen runtime. The attack suite must become an automated regression test in WP-03 and run against new WebView2 versions.
- The shell's own code is part of the boundary: an XSS in the shell defeats it.
- Each live module costs memory, so lazy activation and unloading are requirements, not optimizations.

- The host learns the renderer processes from WebView2 (`ICoreWebView2Environment8`) and holds a handle to each. One that appears while a module is open belongs to the newest opening. If WebView2 does not tell its processes, no module opens. The more detailed `GetProcessExtendedInfos` is not used, because Qne crashed with it on WebView2 131.
- After a reload of the shell, no process that already exists is ended, because the shell may have moved to any of them. So Qne refuses to reload while a process of a module still runs.
- Only one Qne can use a data folder. A second one asks the first to show its window, and ends. Two would share WebView2's processes, so a flood in one could end the other's page, and they would overwrite each other's files.

## Reversal

Move to a WebView per module if a future runtime stops giving modules separate processes, or if a sandbox escape is found that a WebView would contain. The message contract would stay the same. Community code stays disabled until gate G6 in any case.
