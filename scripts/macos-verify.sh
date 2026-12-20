#!/usr/bin/env bash
# Non-destructive macOS build and test verification script for DiskPilot.
# Stops before GUI launch or any filesystem mutation tests.

set -u

EXPECTED_BRANCH="advance-features"
EXPECTED_COMMIT="f5e64fca9b68f21b7c03eadac79fe92e5d2b4dd1"

echo "=== DiskPilot macOS Non-Destructive Verification ==="
echo "Date:        $(date -u '+%Y-%m-%dT%H:%M:%SZ')"
echo "OS:          $(sw_vers -productName 2>/dev/null || uname -s) $(sw_vers -productVersion 2>/dev/null || true)"
echo "Build:       $(sw_vers -buildVersion 2>/dev/null || true)"
echo "Arch:        $(uname -m)"
echo "Rustc:       $(rustc --version 2>/dev/null || echo 'not found')"
echo "Cargo:       $(cargo --version 2>/dev/null || echo 'not found')"
echo "Xcode CLT:   $(xcode-select -p 2>/dev/null || echo 'not found')"

CURRENT_BRANCH="$(git branch --show-current 2>/dev/null || echo 'unknown')"
CURRENT_COMMIT="$(git rev-parse HEAD 2>/dev/null || echo 'unknown')"
DIRTY_STATUS="$(git status --porcelain 2>/dev/null || echo 'unknown')"

echo "Branch:      ${CURRENT_BRANCH} (expected: ${EXPECTED_BRANCH})"
echo "Commit:      ${CURRENT_COMMIT} (expected: ${EXPECTED_COMMIT})"
if [ -z "${DIRTY_STATUS}" ]; then
  echo "Tree:        clean"
else
  echo "Tree:        dirty (uncommitted changes present)"
fi

if [ "${CURRENT_BRANCH}" != "${EXPECTED_BRANCH}" ] || [ "${CURRENT_COMMIT}" != "${EXPECTED_COMMIT}" ]; then
  echo "WARNING: Repository baseline does not match expected branch/commit."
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
  echo "Binary path: ./target/release/diskpilot"
  echo "Next: Follow docs/testing/MACOS_NATIVE_VERIFICATION.md for manual GUI & isolated /tmp tests."
else
  echo "One or more checks failed. Review EXIT_CODE lines above."
fi

exit "${overall_rc}"
