#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

echo "==> Compiling native Tauri package..."
cd "${REPO_ROOT}"
# Updater artifacts need the release signing key, and repackaging below would void the signature.
npm run tauri build -- --bundles deb --config '{"bundle":{"createUpdaterArtifacts":false}}'

DEB_DIR="${REPO_ROOT}/src-tauri/target/release/bundle/deb"
VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
PACKAGE="openvpn-gui_${VERSION}_$(dpkg --print-architecture)"
DEB_FILE="${DEB_DIR}/${PACKAGE}.deb"

# Tauri writes the builder's UID into the .deb archive header, where a UID above 999999
# (domain accounts) overflows and corrupts the package: rebuild it with dpkg-deb.
echo "==> Repackaging ${DEB_FILE}..."
TMP_DIR=$(mktemp -d)
trap 'rm -rf "${TMP_DIR}"' EXIT
cp -a "${DEB_DIR}/${PACKAGE}/data/." "${TMP_DIR}/"
cp -a "${DEB_DIR}/${PACKAGE}/control" "${TMP_DIR}/DEBIAN"
chmod -R go-w "${TMP_DIR}"
chmod 755 "${TMP_DIR}"
dpkg-deb --root-owner-group -b "${TMP_DIR}" "${DEB_FILE}"

echo "==> Done! Final package is ready: ${DEB_FILE}"
