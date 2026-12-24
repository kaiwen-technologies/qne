# Development setup (Windows)

| Tool | Version | Check |
|---|---|---|
| Visual Studio 2022, Desktop C++ | MSVC 14.4x, Windows SDK 10.0.26100 | `vswhere` |
| Rust | pinned in `rust-toolchain.toml` | `rustc -V` |
| Node | 22 | `node -v` |
| pnpm | 11 | `pnpm -v` |
| WebView2 runtime | Evergreen | Windows Settings, Apps |

## Building SQLCipher

`qne-storage` builds OpenSSL from source ([ADR-0004](../adr/0004-encrypted-storage-and-key-recovery.md)). It needs a native Windows Perl and NASM 3.02. Git for Windows ships an MSYS Perl that cannot do this. Portable copies are enough; nothing has to be installed system-wide.

```powershell
$env:OPENSSL_SRC_PERL = "<strawberry>\perl\bin\perl.exe"
$env:OPENSSL_RUST_USE_NASM = "1"
$env:PATH = "<nasm>;$env:PATH"
```

The first build is slow. Later builds reuse it. Without `OPENSSL_RUST_USE_NASM=1`, a missing NASM silently produces a slower build.

Model weights are not part of setup. Do not download any (specification section 64).
