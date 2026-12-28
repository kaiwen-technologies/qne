# Architecture

Baseline: master specification sections 4, 22-23, 35, 41-42, 50-51, 56-58. This page records the boundaries the code enforces; the specification holds the product reasoning.

```
        apps/desktop (Tauri composition root)
         |            |               |
   React shell   module hosts    infrastructure crates
   (trusted)     (isolated)      storage, jobs, package-manager, ...
                                      |
                                 crates/core (contracts, no I/O)
```

Dependencies point downward only. The desktop app asks Qore what a typed command means ([ADR-0016](docs/adr/0016-qore-in-the-command-palette.md)); Qore never depends on Qne.

## Trust zones

| Zone | Contains | May do |
|---|---|---|
| Core | Rust process | Everything; owns keys, database, network, files |
| Shell | Main WebView, official UI | Call allow-listed IPC commands |
| Module host | One isolated context per module | Send messages on a host-bound channel; no Tauri IPC, no network by default |
| Outside | Packages, catalogs, web content, mail | Nothing until validated |

See [security architecture](docs/architecture/SECURITY.md) and the [threat model](docs/architecture/THREAT_MODEL.md).

## Module state

Installation, activation, visibility, health, update and job are separate dimensions (specification section 41). They are never collapsed into one enum; the UI derives labels from them.

## What is proven

Architecture is only as settled as its evidence. Each gate's status and evidence is in [STATUS.md](docs/work-packages/STATUS.md).
