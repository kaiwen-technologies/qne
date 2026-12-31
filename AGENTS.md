# Qne - agent instructions

Authority: `docs/specifications/MASTER_SPECIFICATION.md` (Turkish; sections 61-65 win over earlier ones). Decisions: `docs/adr/`. Current state: `docs/work-packages/STATUS.md`.

## Layout

- `crates/core`: platform-independent contracts and domain types. No I/O, no Tauri, no async runtime.
- Other `crates/*`: infrastructure. They depend on `core`, never on each other's internals, never on `apps/`.
- `apps/desktop`: the Tauri composition root. Wiring only.
- `modules/`: Qne's own modules. They use only `packages/module-sdk`, like those of anybody else.
- `schemas/` and `fixtures/`: cross-repository contracts. Changing one is a contract change: see `docs/architecture/CONTRACTS.md`.

Create a crate or package when it has real code, not in advance.

## Commands

```
pnpm install --frozen-lockfile
pnpm check
pnpm test
pnpm build                # required before compiling the desktop crate
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p qne-desktop --features custom-protocol
node apps/desktop/scripts/smoke.mjs target/release/qne-desktop.exe
```

Format only with `pnpm -C apps/desktop exec biome check --write .`. Contract files, fixtures and the specification are byte-sensitive.

## Rules that always apply

- Work on a feature branch. Conventional Commits, small atomic commits, draft PRs.
- No force-push, hard reset, merge, release, visibility change or license choice without the owner's explicit approval.
- Never download model weights, tokenizers, OCR data or datasets, directly or through a dependency's build script or default feature. Mock-based results are never reported as real-model results.
- Never commit secrets, personal data or user databases. Never log payloads, tokens or user text.
- Claim only what was run. A result needs its command and output recorded; anything skipped, blocked or unmeasured is written down as such.
- A change to approved product scope needs the owner's approval. A reversible technical decision needs an ADR.
- Add a dependency only when it is used. Record why in the PR.

## Security invariants

- The host decides a caller's identity from the channel it arrived on. An ID claimed by a module is never trusted.
- Module access is denied by default. Untrusted code never runs in the main React context.
- Nothing from a package is executed or shown as installed before signature, digest and compatibility checks pass.
- Uninstall keeps user data. Deleting data is a separate, explicitly confirmed operation.
- Modules never receive raw SQL access or touch another module's data.
