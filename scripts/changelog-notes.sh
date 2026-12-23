#!/usr/bin/env bash
# Prints the CHANGELOG.md section of one version: the notes of its release.
# Usage: changelog-notes.sh <version>. Fails when the version has no entry.
set -euo pipefail

VERSION="$1"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

notes="$(awk -v heading="## [$VERSION]" '
  index($0, heading) == 1 { found = 1; next }
  found && (/^## \[/ || /^\[[^]]+\]: /) { exit }
  found
' "$ROOT/CHANGELOG.md")"

if ! grep -q '[^[:space:]]' <<<"$notes"; then
  echo "Error: CHANGELOG.md has no entry for $VERSION." >&2
  exit 1
fi
sed '/./,$!d' <<<"$notes"
