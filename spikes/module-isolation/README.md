# Spike: module isolation (gate G01)

An experiment, not product code. A Tauri app runs a hostile module that tries to escape, plus two benign modules. Canary servers on loopback and a counter in the privileged command record what really happened, so the result does not depend on the module's own report.

Decision: [ADR-0007](../../docs/adr/0007-module-isolation.md). Results: [report](../../docs/reports/validation/module-isolation-2026-12-24.md).

```
cargo build --release
target/release/module-isolation-spike.exe <mode> <result.json> [netblock] [nortc] [hold:<n>]
python summarize.py <directory of results>
powershell -File kill-renderer.ps1
powershell -Command "& ./measure-memory.ps1 -Counts 0,1,5,10"
```

| Argument | Meaning |
|---|---|
| `control` | Same attacks with no sandbox and no module CSP. Proves that the probes work |
| `iframe` / `webview` | Protected module in a sandboxed frame, or in its own WebView |
| `lifecycle` | Version swap, hang, recovery, 100 activations |
| `netblock` | Dead proxy for the whole WebView |
| `nortc` | Removes WebRTC in every frame before page scripts |
| `hold:<n>` | Opens n idle modules and waits, for measurement |

`QNE_SPIKE_OPEN_ACL=1` builds with Tauri's default command permissions. Delete the generated `permissions/` folder first, or the previous declaration stays active.
