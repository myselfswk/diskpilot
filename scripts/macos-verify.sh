#!/usr/bin/env bash
# Non-destructive macOS build and test verification script for DiskPilot.
# Stops before GUI launch or any filesystem mutation tests.

set -u

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${REPO_ROOT}" || {
  echo "ERROR: Could not change directory to repository root: ${REPO_ROOT}"
  exit 1
}

if [ ! -f "${REPO_ROOT}/Cargo.toml" ]; then
  echo "ERROR: Cargo.toml not found in ${REPO_ROOT}. Run from the DiskPilot repository."
  exit 1
fi

EXPECTED_COMMIT="ea48f1c6d9b9a3d3aca36541b63b14c7f2f0240c"

echo "=== DiskPilot macOS Non-Destructive Verification ==="
echo "Date:        $(date -u '+%Y-%m-%dT%H:%M:%SZ')"
echo "Repo Root:   ${REPO_ROOT}"
echo "OS:          $(sw_vers -productName 2>/dev/null || uname -s) $(sw_vers -productVersion 2>/dev/null || true)"
echo "Build:       $(sw_vers -buildVersion 2>/dev/null || true)"
echo "Arch:        $(uname -m)"

if [ "$(uname -s)" = "Darwin" ] && ! xcode-select -p >/dev/null 2>&1; then
  echo "ERROR: Xcode Command Line Tools are not installed."
  echo "Install them with: xcode-select --install"
  exit 1
fi

if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  echo "ERROR: Rust / Cargo not found in PATH."
  echo "Install the stable Rust toolchain via https://rustup.rs and restart your shell."
  exit 1
fi

echo "Rustc:       $(rustc --version)"
echo "Cargo:       $(cargo --version)"
echo "Xcode CLT:   $(xcode-select -p 2>/dev/null || echo 'n/a')"

CURRENT_BRANCH="$(git branch --show-current 2>/dev/null || echo 'unknown')"
CURRENT_COMMIT="$(git rev-parse HEAD 2>/dev/null || echo 'unknown')"
DIRTY_STATUS="$(git status --porcelain 2>/dev/null || echo 'unknown')"

echo "Branch:      ${CURRENT_BRANCH}"
echo "Commit:      ${CURRENT_COMMIT} (expected baseline: ${EXPECTED_COMMIT})"
if [ -z "${DIRTY_STATUS}" ]; then
  echo "Tree:        clean"
else
  echo "Tree:        dirty (uncommitted changes present)"
fi

if [ "${CURRENT_COMMIT}" != "${EXPECTED_COMMIT}" ]; then
  echo "NOTE: HEAD (${CURRENT_COMMIT}) differs from baseline ${EXPECTED_COMMIT} (expected if testing a newer local commit)."
fi

echo ""
echo "=== Running Non-Destructive Cargo Checks ==="

run_step() {
  local label="$1"
  shift
  echo ""
  echo ">>> ${label}: $*"
  "$@"
  local rc=$?
  echo "EXIT_CODE[${label}]=${rc}"
  return "${rc}"
}

overall_rc=0

run_step "fmt" cargo fmt --check || overall_rc=1
run_step "check" cargo check --locked || overall_rc=1
run_step "clippy" cargo clippy --locked --all-targets --all-features -- -D warnings || overall_rc=1
run_step "test" cargo test --locked || overall_rc=1
run_step "release_build" cargo build --release --locked || overall_rc=1

echo ""
echo "=== Summary ==="
if [ "${overall_rc}" -eq 0 ]; then
  echo "All non-destructive build/test checks passed (exit 0)."
  echo "Binary path: ${REPO_ROOT}/target/release/diskpilot"
  echo "Next: Follow docs/testing/MACOS_NATIVE_VERIFICATION.md for manual GUI & isolated /tmp tests."
else
  echo "One or more checks failed. Review EXIT_CODE lines above."
fi

exit "${overall_rc}"
