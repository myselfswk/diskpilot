# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability or a filesystem-safety bug in DiskPilot, please **do not** open a public GitHub issue with exploit details.

Once the public repository is hosted on GitHub, report vulnerabilities privately through **GitHub Security Advisories (Private Vulnerability Reporting)** under the repository's **Security** tab. Include:

- A clear description of the issue and potential impact.
- Steps to reproduce or a minimal proof of concept.
- Your operating system and Rust toolchain version.

## Filesystem Safety Principles

Because DiskPilot interacts with real user files, filesystem safety is treated as a security-critical requirement:

1. No automatic permanent deletion.
2. Symlinks are never followed by default during recursive scans.
3. Scans stay strictly within the user-selected scope.
4. No silent privilege elevation.
5. Destructive operations require explicit dry-run/preview and user confirmation.
6. Restoration checks for filename conflicts before writing.
7. Same-filesystem atomic quarantine and startup crash recovery journal details are documented in [docs/SECURITY.md](docs/SECURITY.md).

## Dependency Security

DiskPilot is local-first and makes no network requests during normal operation. Dependencies are audited with `cargo-audit` and `cargo-deny`, and `Cargo.lock` is kept synchronized with `Cargo.toml`.
