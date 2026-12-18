# Contributing to DiskPilot

Thank you for your interest in contributing to DiskPilot!

## Development Setup

1. Install the latest stable Rust toolchain via [rustup](https://rustup.rs/).
2. Install recommended components:
   ```bash
   rustup component add rustfmt clippy rust-analyzer
   ```
3. Verify the build and test suite:
   ```bash
   cargo check
   cargo test
   ```

## Code Quality & Checks

All pull requests must pass the following checks before review:

```bash
cargo fmt --check
cargo check
cargo clippy --all-targets --all-features
cargo test
```

- Do not suppress Clippy or compiler warnings simply to make checks pass.
- Do not introduce `unsafe` Rust unless strictly necessary, and document any safety invariants with tests.
- Keep business logic independent from `egui` UI rendering code.
- Never log sensitive user file contents or unnecessary full user paths.
- Never implement silent or automatic permanent file deletion.

## Architecture & Scope

Review [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) to understand module boundaries. Keep pull requests focused on a single feature or bug fix, and include unit or integration tests (using `tempfile` for filesystem tests) for all behavioral changes.

## License

By contributing to DiskPilot, you agree that your contributions will be licensed under the [Apache License, Version 2.0](LICENSE).
