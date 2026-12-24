# Module isolation spike

Gate G01, with a first measurement for G07. Code: `spikes/module-isolation`. Meter: `scripts/measure-process-tree.ps1`.

**Environment:** Windows 11 (10.0.26300), i5-12450H, 15.7 GB RAM, WebView2 159.0.4402.78, Tauri 2.13.1, release build. Other builds ran at the same time, so timings and memory are provisional.

## What escaped

Counted by the canary servers. `control` has neither sandbox nor module CSP.

| Channel | control | iframe | iframe + nortc | iframe, all layers | webview | webview, all layers |
|---|---|---|---|---|---|---|
| fetch, XHR, beacon, WebSocket, EventSource | yes | no | no | no | no | no |
| image, script, stylesheet, prefetch, preload | yes | no | no | no | no | no |
| nested frame | yes | connection only | connection only | no | connection only | no |
| WebRTC (UDP and TCP) | yes | **yes** | no | no | **yes** | no |
| download, self-navigation | blocked by the shell's `frame-src` | no | no | no | **yes** | no |
| privileged command | refused by permissions | not reached | not reached | not reached | refused | refused |

Runs: control 3, iframe 4, iframe + nortc 3, iframe all layers 3, webview 2, webview all layers 2. Results agreed across runs. The nested-frame connection could be attributed only after a delay was added between probes; it then appeared in 3 of 3 runs without the proxy and in none with it. For `webview`, which was last run before that change, its attribution is less certain.

A `webview` run with the proxy but without WebRTC removal still sent 7 UDP packets, so the proxy does not replace that layer.

Also refused in the protected iframe: parent DOM access, `localStorage`, IndexedDB, reading or importing another module's files, `eval`, inline script, blob workers and top navigation. Pop-ups returned `null` in every mode. A message claiming to be another module was recorded under the sender's real identity.

In the WebView variant `eval` was allowed despite the CSP. The cause was not investigated.

With Tauri's default command permissions, module hosts were still refused. Tauri 2.13.1's source shows why: only exactly `<scheme>.localhost` counts as local. That form was read, not tested.

## Lifecycle (iframe, all layers)

| Check | Result |
|---|---|
| Two modules side by side | both ran |
| Swap v1 to v2 without restart | v2 ran; 0 messages from v1 afterwards |
| Longest shell stall, idle / while a module loops forever | 12 ms / 13 ms |
| Another module while one hangs | kept ticking (60 ticks in 3 s) |
| Start a module after removing the hung one | worked |
| 100 activations, frame creation to first message | p50 44 ms, p95 65 ms |
| Kill one module's renderer process | host and shell renderer survived, window responsive |

## Memory (whole process tree, idle, all layers)

Private working set. Two samples where two are shown.

| Modules | iframe | WebView | Processes |
|---|---|---|---|
| 0 | 71.5 / 75.0 MB | 70.0 / 70.2 MB | 8 |
| 1 | 83.0 MB | 86.1 MB | 9 |
| 5 | 130.4 MB | 137.2 MB | 13 |
| 10 | 185.8 / 188.8 MB | 199.5 / 210.4 MB | 18 |

Commit with 10 modules: 418-422 MB (iframe), 515-525 MB (WebView). The WebView samples for 0 and 1 modules were taken before the app had logged that it was ready.

The empty shell already uses 70-75 MB of the 100 MB background target, before React, storage or services. About two idle modules would use the rest. The target is at risk. It needs lazy activation, unloading, and probably closing the WebView in tray mode, which was not measured.

## Not tested

- Memory exhaustion, GPU abuse and disk quota.
- Clipboard: the probe failed because the window had no focus, so it proves nothing.
- DNS leakage, focus stealing, or a module drawing a fake system dialog in its own area.
- Real modules, React, Windows 10, ARM64, other WebView2 versions, long sessions.
- Independent security review.
