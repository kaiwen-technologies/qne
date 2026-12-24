# Threat model (WP-00 draft)

Assets: user content, credentials and tokens, encryption keys, signing trust root, host integrity.

Out of scope: an attacker who already runs code as the same Windows user or as administrator, and hardware attacks. Local encryption protects data at rest, not a compromised session.

| ID | Threat | Boundary | Required control | Gate |
|---|---|---|---|---|
| T01 | Module calls privileged IPC | Module to core | Separate origin, no Tauri bridge in module contexts, host-bound identity | G01 |
| T02 | Module impersonates another | Module to core | Identity from the channel | G01 |
| T03 | Module reads another module's or profile's data | Core storage | Scoped API, no raw SQL, per-profile database | G01, G02 |
| T04 | Data exfiltration from module UI | Module to network | CSP deny, no navigation or popups, host-mediated network | G01 |
| T05 | Module hangs or exhausts resources | Module to host | Timeouts, quotas, terminate and recover | G01 |
| T06 | Forged or altered package | Registry to client | Signature, digest, size | G03 |
| T07 | Replay of an old catalog or version | Registry to client | Monotonic version, expiry, no silent downgrade | G03 |
| T08 | Signing key compromise | Registry | Root rotation, thresholds, revocation | G03, G04 |
| T09 | Archive traversal, links, decompression bomb | Package to disk | Strict entry validation, quotas, staging | G03 |
| T10 | Crash or power loss mid-update | Disk | Journal, idempotent recovery | G03 |
| T11 | Malicious PR steals secrets or poisons a build | PR to CI | No secrets, read-only token, separate build and sign jobs, pinned actions | G04 |
| T12 | Stolen disk or backup exposes data | Disk | Database, media and backup encryption, OS-protected key | G02 |
| T13 | Lost key makes data unrecoverable | User | Explicit recovery design, tested | G02 |
| T14 | Duplicate side effects after a crash | Jobs | Leases, idempotency, outbox | G06 |
| T15 | Voice or fuzzy match triggers a destructive action | Qore to host | Negation, ambiguity, confirmation, recheck at execution | G08 |
| T16 | Hostile Markdown, HTML or images in listings or mail | Content to shell | Safe renderer, no raw HTML, no SVG, size limits | WP-05, WP-08 |
| T17 | Dependency compromise | Build | Lockfiles, audit, pins, SBOM | G04, G11 |
| T18 | Sensitive text in logs | Core | Structured logs without payloads | WP-02 |
