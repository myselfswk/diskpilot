# Releasing DiskPilot

This document describes the verification, packaging, and release process for DiskPilot.

## 1. Pre-Release Verification Checklist

Run the full validation suite locally before tagging a release:

```bash
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
cargo build --release --locked
```

If `cargo-audit` and `cargo-deny` are installed locally, also run:

```bash
cargo audit
cargo deny check
```

Verify that:
- `Cargo.lock` is up to date and committed.
- No untracked `.db`, `.log`, or temporary files exist in the repository root.
- `README.md`, `docs/PLATFORM_SUPPORT.md`, and `SECURITY.md` match the release version and capabilities.

## 2. Automated CI & Release Workflows

- **CI (`.github/workflows/ci.yml`)**: Runs on every push and pull request across `windows-latest`, `macos-latest`, and `ubuntu-latest` (`cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked`, `cargo build --locked`, plus `cargo-deny` and `cargo-audit`).
- **Release (`.github/workflows/release.yml`)**: Triggered by pushing a `v*` tag (e.g. `v0.1.0`) or via `workflow_dispatch`. Builds `--release --locked` binaries for:
  - `x86_64-pc-windows-msvc` (`.zip`)
  - `aarch64-apple-darwin` (`.tar.gz`)
  - `x86_64-apple-darwin` (`.tar.gz`)
  - `x86_64-unknown-linux-gnu` (`.tar.gz`)

  Generates `SHA256SUMS.txt` and attaches the unsigned portable archives to the GitHub Release.

## 3. Manual Tagging Procedure (Maintainers)

1. Ensure `Cargo.toml` `version` matches the target release version.
2. Confirm CI is green on the release commit.
3. Create and push an annotated tag:
   ```bash
   git tag -a v0.1.0 -m "DiskPilot v0.1.0"
   git push origin v0.1.0
   ```
4. Verify the `Release` GitHub Actions workflow completes and inspect the generated release notes, archives, and `SHA256SUMS.txt`.
