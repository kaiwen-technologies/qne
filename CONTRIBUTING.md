# Contributing

The repository is private and pre-alpha. External contributions are not open yet.

1. Branch from `main`: `feat/`, `fix/`, `docs/`, `chore/`, `test/`.
2. Use [Conventional Commits](https://www.conventionalcommits.org/). Keep each commit buildable.
3. Run the commands in [AGENTS.md](AGENTS.md) before pushing.
4. Open a draft PR covering scope, evidence (commands and results), risks, and any cross-repository dependency with its pinned commit and merge order.
5. Someone other than the author reviews before merge.

## Merge control

GitHub does not enforce branch protection on private repositories on the organization's current plan. Until it does, `main` is protected by agreement: no direct pushes, and merge only after CI is green, review is done and the owner approves.

## Versioning

SemVer. Core, module SDK and each module are versioned independently. Contract changes follow [CONTRACTS.md](docs/architecture/CONTRACTS.md).
