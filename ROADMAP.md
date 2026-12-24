# Roadmap

Qne holds the authoritative cross-repository roadmap (specification sections 17, 54, 61). The order is a dependency graph, not a strict sequence. Current state is tracked only in [STATUS.md](docs/work-packages/STATUS.md).

| WP | Scope | Repositories | Depends on |
|---|---|---|---|
| WP-00 | Architecture and technical spikes | all | - |
| WP-01 | Engineering foundation: CI, tests, versioning, contracts | all | WP-00 contracts |
| WP-02 | Rust core: storage, identity, security, settings, events, jobs | qne | G02, G06 |
| WP-03 | Dynamic modules: SDK, catalog, two sample modules, lifecycle | qne, qne-registry | G01, G03, G04, WP-02 |
| WP-04 | Qore MVP: graph, context, typed resolver, host adapter | qore, qne | G05 |
| WP-05 | Application experience: onboarding, shell, theme, i18n, store | qne | WP-02, WP-03 |
| WP-06 | Speech infrastructure (real models need owner approval) | qne, qore | WP-02, WP-04 |
| WP-07 | Personal modules, starting with Notes + Tasks/Habits | qne | WP-03, WP-05 |
| WP-08 | Extended modules and integrations, split into slices | qne | WP-07 |
| WP-09 | Security, performance, accessibility, release | all | all |

Deferred by decision: Company edition, mobile, general AI, custom marketplaces, public community modules (blocked on gate G6).
