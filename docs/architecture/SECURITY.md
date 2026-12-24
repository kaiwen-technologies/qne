# Security architecture

Baseline: specification sections 12, 23, 42, 46, 56, 57. Threats: [THREAT_MODEL.md](THREAT_MODEL.md).

## Decisions in force

- **Identity comes from the channel.** The host binds an identity to each module context when it creates it. IDs inside messages are ignored for authorization.
- **Deny by default** for IPC, network, files, clipboard, process and storage. A capability is granted per profile and module, and checked at execution.
- **Risk is enforced by the host.** High and critical actions require confirmation tied to the exact target and parameters. A resolver score never authorizes anything.
- **UI lock is not encryption.** They are separate features and are described separately to the user.
- **No custom cryptography.** Formats carry an algorithm and version so they can migrate.

## Open

Isolation method (G01), encryption and key recovery (G02), update trust (G03) and CI trust (G04) are open until their evidence is accepted. See [STATUS.md](../work-packages/STATUS.md).
