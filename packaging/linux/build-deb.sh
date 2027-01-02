#!/usr/bin/env bash
set -euo pipefail

VERSION="0.2.0"
ARCH="amd64"
PKG_NAME="govor"
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
STAGE="${DIST_DIR}/${PKG_NAME}_${VERSION}_${ARCH}"

echo "Building release binaries..."
cargo build --release --workspace --manifest-path "${ROOT_DIR}/Cargo.toml"

rm -rf "${STAGE}"
mkdir -p "${STAGE}/DEBIAN"
mkdir -p "${STAGE}/usr/bin"
mkdir -p "${STAGE}/usr/share/applications"
mkdir -p "${STAGE}/usr/share/icons/hicolor/scalable/apps"
mkdir -p "${STAGE}/usr/share/doc/${PKG_NAME}"

install -m 0755 "${ROOT_DIR}/target/release/govor" "${STAGE}/usr/bin/govor"
install -m 0755 "${ROOT_DIR}/target/release/govor-cli" "${STAGE}/usr/bin/govor-cli"
install -m 0644 "${ROOT_DIR}/packaging/linux/govor.desktop" "${STAGE}/usr/share/applications/govor.desktop"
install -m 0644 "${ROOT_DIR}/packaging/linux/govor.svg" "${STAGE}/usr/share/icons/hicolor/scalable/apps/govor.svg"
install -m 0644 "${ROOT_DIR}/README.md" "${STAGE}/usr/share/doc/${PKG_NAME}/README.md"
if [ -f "${ROOT_DIR}/THIRD_PARTY_LICENSES.md" ]; then
  install -m 0644 "${ROOT_DIR}/THIRD_PARTY_LICENSES.md" "${STAGE}/usr/share/doc/${PKG_NAME}/THIRD_PARTY_LICENSES.md"
fi

cat > "${STAGE}/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Depends: libc6, libssl3, libwayland-client0, libx11-6, libxi6, libxtst6, libxkbcommon0, libxkbcommon-x11-0
Maintainer: Govor Maintainers <dev@govor.local>
Description: Local on-device voice dictation powered by TinyASR
 Hold a global hotkey in any app, speak Croatian or English, release,
 and clean text appears at the cursor. All speech recognition runs
 locally using TinyASR and Silero VAD. No accounts, no telemetry.
EOF

OUT_DEB="${DIST_DIR}/${PKG_NAME}_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "${STAGE}" "${OUT_DEB}"
rm -rf "${STAGE}"
echo "Built ${OUT_DEB}"
