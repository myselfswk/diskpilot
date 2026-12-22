#!/usr/bin/env bash
# Package a runnable macOS .app bundle and portable .tar.gz archive in dist/.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${REPO_ROOT}"

VERSION="$(grep -m1 '^version = ' Cargo.toml | sed 's/version = "\(.*\)"/\1/')"
ARCH="$(uname -m)"
if [ "${ARCH}" = "arm64" ]; then
  TARGET="aarch64-apple-darwin"
else
  TARGET="x86_64-apple-darwin"
fi

echo "Building DiskPilot v${VERSION} (${TARGET})..."
cargo build --release --locked

BIN_PATH="${REPO_ROOT}/target/release/diskpilot"
DIST_DIR="${REPO_ROOT}/dist"
APP_BUNDLE="${DIST_DIR}/DiskPilot.app"
STAGE_DIR="${DIST_DIR}/diskpilot-v${VERSION}-${TARGET}"
ARCHIVE_PATH="${DIST_DIR}/diskpilot-v${VERSION}-${TARGET}.tar.gz"

rm -rf "${APP_BUNDLE}" "${STAGE_DIR}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources" "${STAGE_DIR}"

cp "${BIN_PATH}" "${APP_BUNDLE}/Contents/MacOS/diskpilot"
chmod +x "${APP_BUNDLE}/Contents/MacOS/diskpilot"

cat > "${APP_BUNDLE}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>DiskPilot</string>
    <key>CFBundleDisplayName</key>
    <string>DiskPilot</string>
    <key>CFBundleIdentifier</key>
    <string>org.diskpilot.DiskPilot</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>diskpilot</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

cp "${BIN_PATH}" "${STAGE_DIR}/diskpilot"
chmod +x "${STAGE_DIR}/diskpilot"
cp LICENSE README.md SECURITY.md "${STAGE_DIR}/"
tar -czf "${ARCHIVE_PATH}" -C "${DIST_DIR}" "diskpilot-v${VERSION}-${TARGET}"

(cd "${DIST_DIR}" && shasum -a 256 "diskpilot-v${VERSION}-${TARGET}.tar.gz" > SHA256SUMS.txt)

echo "Created runnable macOS app bundle: ${APP_BUNDLE}"
echo "Created portable archive:          ${ARCHIVE_PATH}"
echo "Created checksums:                 ${DIST_DIR}/SHA256SUMS.txt"
