#!/usr/bin/env bash
# Signs the packages of one version and writes the latest.json of the updater next to them.
# Usage: sign-release.sh <directory> <version> <download-base-url> [notes]
# The key comes from TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD.
# TAURI is the Tauri CLI (default: node_modules/.bin/tauri).
set -euo pipefail

DIR="$1" VERSION="$2" BASE_URL="$3" NOTES="${4:-See the assets below for the latest version.}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="${TAURI:-$ROOT/node_modules/.bin/tauri}"
DEB="openvpn-gui_${VERSION}_amd64.deb"
RPM="openvpn-gui-${VERSION}-1.x86_64.rpm"
: "${TAURI_SIGNING_PRIVATE_KEY:?is not set}"

for package in "$DEB" "$RPM"; do
  # The signed version stops a tampered manifest from offering an old package as new.
  "$TAURI" signer sign --app-version "$VERSION" "$DIR/$package" >/dev/null
done

# Same platform keys as the manifest tauri-action wrote.
python3 -I - "$DIR" "$VERSION" "$BASE_URL" "$NOTES" "$DEB" "$RPM" <<'PY'
import datetime, json, pathlib, sys

directory, version, base, notes, deb, rpm = sys.argv[1:]
directory = pathlib.Path(directory)

def entry(name):
    signature = (directory / f"{name}.sig").read_text().strip()
    return {"url": f"{base}/{name}", "signature": signature}

manifest = {
    "version": version,
    "notes": notes,
    "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": {
        "linux-x86_64": entry(deb),
        "linux-x86_64-deb": entry(deb),
        "linux-x86_64-rpm": entry(rpm),
    },
}
(directory / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n")
PY
echo "==> $DIR/latest.json"
