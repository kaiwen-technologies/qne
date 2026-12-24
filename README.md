# Qne

A local-first, modular personal workspace for Windows, powered by Rust and Tauri.

**Status: pre-alpha engineering.** WP-00 (architecture and technical spikes) is in progress. Nothing here is released or ready for daily use. See [work-package status](docs/work-packages/STATUS.md).

Related repositories: [qore](https://github.com/kaiwen-technologies/qore) (semantic UI engine) and [qne-registry](https://github.com/kaiwen-technologies/qne-registry) (module catalog).

## Build

Requires Windows 10/11 x64, Visual Studio 2022 C++ tools, the WebView2 runtime, Rust (pinned in `rust-toolchain.toml`), Node 22 and pnpm 11.

```
cargo test --workspace --locked
```

[docs/development/SETUP.md](docs/development/SETUP.md) lists additional prerequisites.

## Documentation

- [Master specification](docs/specifications/MASTER_SPECIFICATION.md): the product and engineering baseline
- [Architecture](ARCHITECTURE.md) and [decision records](docs/adr/README.md)
- [Roadmap](ROADMAP.md) and [status](docs/work-packages/STATUS.md)
- [Contributing](CONTRIBUTING.md) and [security](SECURITY.md)

## License

No license has been chosen yet. All rights reserved until one is.
