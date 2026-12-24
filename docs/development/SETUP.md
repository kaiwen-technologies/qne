# Development setup (Windows)

| Tool | Version | Check |
|---|---|---|
| Visual Studio 2022, Desktop C++ | MSVC 14.4x, Windows SDK 10.0.26100 | `vswhere` |
| Rust | pinned in `rust-toolchain.toml` | `rustc -V` |
| Node | 22 | `node -v` |
| pnpm | 11 | `pnpm -v` |
| WebView2 runtime | Evergreen | Windows Settings, Apps |

Git for Windows ships an MSYS Perl that cannot build OpenSSL for MSVC. Any crate that vendors OpenSSL needs a native Windows Perl.

Model weights are not part of setup. Do not download any (specification section 64).
