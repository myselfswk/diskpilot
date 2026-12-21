#!/usr/bin/env bash
# Non-destructive Linux build and test verification script for DiskPilot.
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

EXPECTED_COMMIT="2d7ab02432d4043d8257c0a8c48f0afdfb9f2dc3"

DISTRO="unknown"
if [ -r /etc/os-release ]; then
  # shellcheck disable=SC1091
  . /etc/os-release
  DISTRO="${PRETTY_NAME:-${NAME:-unknown} ${VERSION_ID:-}}"
elif command -v lsb_release >/dev/null 2>&1; then
  DISTRO="$(lsb_release -ds 2>/dev/null || echo 'unknown')"
fi

echo "=== DiskPilot Linux Non-Destructive Verification ==="
echo "Date:        $(date -u '+%Y-%m-%dT%H:%M:%SZ')"
echo "Repo Root:   ${REPO_ROOT}"
echo "Distro:      ${DISTRO}"
echo "Kernel:      $(uname -r)"
echo "Arch:        $(uname -m)"
echo "Display:     WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-<unset>} DISPLAY=${DISPLAY:-<unset>}"

missing_tools=0

if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  echo "ERROR: Rust / Cargo not found in PATH."
  echo "  Install stable Rust via https://rustup.rs and restart your shell."
  missing_tools=1
else
  echo "Rustc:       $(rustc --version)"
  echo "Cargo:       $(cargo --version)"
fi

if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1; then
  echo "ERROR: No C compiler (cc / gcc / clang) found in PATH (required by bundled SQLite and blake3)."
  missing_tools=1
fi

if ! command -v pkg-config >/dev/null 2>&1; then
  echo "ERROR: pkg-config not found in PATH (required by GTK/XKB/XCB/OpenSSL native crates)."
  missing_tools=1
else
  missing_libs=()
  for lib in xkbcommon gtk+-3.0 xcb-render xcb-shape xcb-xfixes openssl; do
    if ! pkg-config --exists "${lib}" 2>/dev/null; then
      missing_libs+=("${lib}")
    fi
  done
  if [ "${#missing_libs[@]}" -gt 0 ]; then
    echo "ERROR: Missing native development libraries via pkg-config: ${missing_libs[*]}"
    missing_tools=1
  fi
fi

if [ "${missing_tools}" -ne 0 ]; then
  echo ""
  echo "Install required build dependencies for your distribution (nothing was installed automatically):"
  echo "  Ubuntu / Debian:"
  echo "    sudo apt-get update && sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libssl-dev"
  echo "  Fedora:"
  echo "    sudo dnf install -y gcc pkgconf-pkg-config libxkbcommon-devel gtk3-devel libxcb-devel openssl-devel"
  echo "  Arch Linux:"
  echo "    sudo pacman -S --needed base-devel pkgconf libxkbcommon gtk3 libxcb openssl"
  exit 1
fi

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
  echo "NOTE: HEAD (${CURRENT_COMMIT}) differs from baseline ${EXPECTED_COMMIT} (expected if testing a newer commit)."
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
  echo "Next: Follow docs/testing/LINUX_NATIVE_VERIFICATION.md for manual GUI & isolated /tmp tests."
else
  echo "One or more checks failed. Review EXIT_CODE lines above."
fi

exit "${overall_rc}"
