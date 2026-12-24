# Security

Pre-alpha software: do not store sensitive data in it.

Report a vulnerability privately to the repository owner through GitHub's private vulnerability reporting where available, or directly. Do not open a public issue.

Design: [security architecture](docs/architecture/SECURITY.md), [threat model](docs/architecture/THREAT_MODEL.md). No custom cryptography; only maintained, reviewed libraries. Third-party module code stays disabled until gate G6 passes.
