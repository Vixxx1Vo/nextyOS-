# Package layers

Package manager adapters are isolated layers, not a shared package database.

- Alpine: apk in a dedicated root/prefix.
- Fedora: dnf/RPM in a dedicated root/prefix.
- Arch: pacman in a dedicated root/prefix.

Each adapter needs root ownership, repository trust, signature checks,
dependency boundaries, file-conflict policy, rollback semantics, and an SBOM.
Do not enable multiple package managers against the same filesystem root until
transactional conflict tests exist.
