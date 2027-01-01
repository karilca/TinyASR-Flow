#!/usr/bin/env bash
set -euo pipefail

VERSION="0.1.0"
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
APPDIR="${DIST_DIR}/Govor.AppDir"

cargo build --release --workspace --manifest-path "${ROOT_DIR}/Cargo.toml"

rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin"
mkdir -p "${APPDIR}/usr/share/applications"
mkdir -p "${APPDIR}/usr/share/icons/hicolor/scalable/apps"

install -m 0755 "${ROOT_DIR}/target/release/govor" "${APPDIR}/usr/bin/govor"
install -m 0755 "${ROOT_DIR}/target/release/govor-cli" "${APPDIR}/usr/bin/govor-cli"
install -m 0644 "${ROOT_DIR}/packaging/linux/govor.desktop" "${APPDIR}/govor.desktop"
install -m 0644 "${ROOT_DIR}/packaging/linux/govor.desktop" "${APPDIR}/usr/share/applications/govor.desktop"
install -m 0644 "${ROOT_DIR}/packaging/linux/govor.svg" "${APPDIR}/govor.svg"
install -m 0644 "${ROOT_DIR}/packaging/linux/govor.svg" "${APPDIR}/usr/share/icons/hicolor/scalable/apps/govor.svg"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/govor" "$@"
EOF
chmod 0755 "${APPDIR}/AppRun"

if command -v appimagetool >/dev/null 2>&1; then
  ARCH=x86_64 appimagetool "${APPDIR}" "${DIST_DIR}/Govor-${VERSION}-x86_64.AppImage"
  echo "Built ${DIST_DIR}/Govor-${VERSION}-x86_64.AppImage"
else
  echo "AppDir prepared at ${APPDIR} (install appimagetool to pack .AppImage)"
fi
